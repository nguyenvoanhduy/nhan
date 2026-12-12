// Sinh test vector mã hoá bằng CHÍNH code của zca-js (MIT) để crate zproto so khớp.
// Mọi khoá / imei ở đây là dữ liệu giả cố định — KHÔNG dùng thông tin tài khoản thật.
// Chạy: cd tools/vectors; npm install --ignore-scripts; node gen.mjs
import crypto from "node:crypto";
import { writeFileSync, readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const zcaDir = resolve(here, "node_modules/zca-js");
const zcaVersion = JSON.parse(readFileSync(resolve(zcaDir, "package.json"), "utf8")).version;
// Import thẳng file nội bộ (package "exports" chỉ mở index).
const utils = await import(pathToFileURL(resolve(zcaDir, "dist/utils.js")).href);
const pako = (await import(pathToFileURL(resolve(here, "node_modules/pako/dist/pako.esm.mjs")).href)).default;
const { ParamsEncryptor, getSignKey, encodeAES, decodeAES, decryptResp, decodeEventData } = utils;

// Bộ sinh số giả ngẫu nhiên có seed để chạy lại ra cùng kết quả.
let seed = 20261212;
const rnd = () => ((seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648);
const bytes = (n) => Buffer.from(Array.from({ length: n }, () => Math.floor(rnd() * 256)));
const fakeImei = (i) => `0f1e2d3c-4b5a-4968-8776-${String(100000000000 + i).slice(-12)}-${"a1b2c3d4e5f60718293a4b5c6d7e8f90".slice(0, 16 + (i % 16))}`;

const out = { source: `zca-js@${zcaVersion}`, generated_by: "tools/vectors/gen.mjs" };

// 1) getSignKey(type, params)
out.sign_key = [
  ["getlogininfo", { imei: fakeImei(1), type: 30, client_version: 695, computer_name: "Web", language: "vi", ts: 1765500000000 }],
  ["getserverinfo", { imei: fakeImei(2), type: 30, client_version: 695, computer_name: "Web" }],
  ["x", { b: "2", a: 1, B: "3", _: "", "10": 10, "9": 9 }],
].map(([type, params]) => ({ type, params, expected: getSignKey(type, params) }));

// 2) ParamsEncryptor: zcid + zcid_ext ngẫu nhiên → encryptKey
out.params_encryptor = [];
for (let i = 0; i < 6; i++) {
  const input = { type: 30, imei: fakeImei(10 + i), firstLaunchTime: 1765400000000 + i * 7919 };
  const pe = new ParamsEncryptor(input);
  const p = pe.getParams();
  out.params_encryptor.push({ ...input, zcid: p.zcid, zcid_ext: p.zcid_ext, enc_ver: p.enc_ver, encrypt_key: pe.getEncryptKey() });
}

// 3) ParamsEncryptor.encodeAES (khoá chuỗi UTF-8) + decryptResp (chiều ngược)
out.login_aes = out.params_encryptor.slice(0, 3).map((pe, i) => {
  const message = JSON.stringify({ imei: pe.imei, computer_name: "Web", language: "vi", ts: 1765500000000 + i, note: "tiếng Việt ✓" });
  const encoded = ParamsEncryptor.encodeAES(pe.encrypt_key, message, "base64", false);
  return { key: pe.encrypt_key, message, encoded, url_encoded: encodeURIComponent(encoded), decrypted: decryptResp(pe.encrypt_key, encodeURIComponent(encoded)) };
});

// 4) encodeAES / decodeAES phiên (khoá = base64 → bytes) với khoá 16/24/32 byte
out.session_aes = [16, 24, 32].flatMap((len) => {
  const secret = bytes(len).toString("base64");
  return ["", "a", JSON.stringify({ toid: "1234567890123456789", message: "Xin chào Nhắn 👋", clientId: 1765500000123, ttl: 0 })].map((plaintext) => {
    const encoded = encodeAES(secret, plaintext);
    return { secret_key: secret, key_len: len, plaintext, encoded, decoded: decodeAES(secret, encodeURIComponent(encoded)) };
  });
});

// 5) decodeEventData (WebSocket): encrypt 0..3
const cipherKey = bytes(32).toString("base64");
const payload = { data: { msgs: [{ msgId: "7700000000000000001", uidFrom: "1234567890123456789", content: "Chào bạn", ts: "1765500000000" }] }, error_code: 0 };
const json = JSON.stringify(payload);
const gcm = (plain) => {
  const iv = bytes(16);
  const aad = bytes(16);
  const c = crypto.createCipheriv("aes-256-gcm", Buffer.from(cipherKey, "base64"), iv);
  c.setAAD(aad);
  const ct = Buffer.concat([c.update(plain), c.final(), c.getAuthTag()]);
  return Buffer.concat([iv, aad, ct]);
};
const deflated = Buffer.from(pako.deflate(Buffer.from(json, "utf8")));
const events = [
  { encrypt: 0, data: json },
  { encrypt: 1, data: deflated.toString("base64") },
  { encrypt: 2, data: encodeURIComponent(gcm(deflated).toString("base64")) },
  { encrypt: 3, data: encodeURIComponent(gcm(Buffer.from(json, "utf8")).toString("base64")) },
];
out.ws_event = { cipher_key: cipherKey, cases: [] };
for (const ev of events) {
  const decoded = await decodeEventData(ev, cipherKey);
  out.ws_event.cases.push({ ...ev, expected: decoded });
}

const target = resolve(here, "../../crates/zproto/tests/vectors.json");
writeFileSync(target, JSON.stringify(out, null, 2) + "\n");
console.log(`Đã ghi ${target} (${zcaVersion})`);
