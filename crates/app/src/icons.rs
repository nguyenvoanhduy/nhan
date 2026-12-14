//! Icon SVG inline (đường vẽ từ Lucide — license ISC).

use dioxus::prelude::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum I {
    Chat,
    Contacts,
    Settings,
    Search,
    UserPlus,
    UsersPlus,
    Video,
    PanelRight,
    Smile,
    SmilePlus,
    Image,
    Paperclip,
    Send,
    Pin,
    PinOff,
    Bell,
    BellOff,
    Reply,
    Forward,
    AtSign,
    More,
    Trash,
    Undo,
    File,
    Play,
    Link,
    X,
    Check,
    CheckCheck,
    Clock,
    Alert,
    LogOut,
    WifiOff,
    Download,
    Refresh,
    Shield,
    Smartphone,
    Spinner,
    Sticker,
    Info,
    Users,
    ChevronLeft,
    ChevronRight,
    ChevronDown,
    ChevronUp,
    Pencil,
    UserMinus,
    UserCheck,
    Sun,
    Moon,
    Monitor,
    HardDrive,
    Keyboard,
    Phone,
    ExternalLink,
}

#[component]
pub fn Icon(
    name: I,
    #[props(default = 20)] size: u32,
    #[props(default)] class: String,
    #[props(default = 2.0)] stroke: f32,
) -> Element {
    let body = match name {
        I::Chat => rsx! {
            path { d: "M7.9 20A9 9 0 1 0 4 16.1L2 22Z" }
        },
        I::Contacts | I::Users => rsx! {
            path { d: "M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2" }
            circle { cx: "9", cy: "7", r: "4" }
            path { d: "M22 21v-2a4 4 0 0 0-3-3.87" }
            path { d: "M16 3.13a4 4 0 0 1 0 7.75" }
        },
        I::Settings => rsx! {
            path { d: "M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z" }
            circle { cx: "12", cy: "12", r: "3" }
        },
        I::Search => rsx! {
            circle { cx: "11", cy: "11", r: "8" }
            path { d: "m21 21-4.3-4.3" }
        },
        I::UserPlus => rsx! {
            path { d: "M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2" }
            circle { cx: "9", cy: "7", r: "4" }
            path { d: "M19 8v6" }
            path { d: "M22 11h-6" }
        },
        I::UsersPlus => rsx! {
            path { d: "M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2" }
            circle { cx: "9", cy: "7", r: "4" }
            path { d: "M22 21v-2a4 4 0 0 0-3-3.87" }
            path { d: "M19 3v6" }
            path { d: "M22 6h-6" }
        },
        I::Video => rsx! {
            path { d: "m16 13 5.223 3.482a.5.5 0 0 0 .777-.416V7.87a.5.5 0 0 0-.752-.432L16 10.5" }
            rect { x: "2", y: "6", width: "14", height: "12", rx: "2" }
        },
        I::PanelRight => rsx! {
            rect { x: "3", y: "3", width: "18", height: "18", rx: "2" }
            path { d: "M15 3v18" }
        },
        I::Smile => rsx! {
            circle { cx: "12", cy: "12", r: "10" }
            path { d: "M8 14s1.5 2 4 2 4-2 4-2" }
            path { d: "M9 9h.01" }
            path { d: "M15 9h.01" }
        },
        I::SmilePlus => rsx! {
            path { d: "M22 11v1a10 10 0 1 1-9-10" }
            path { d: "M8 14s1.5 2 4 2 4-2 4-2" }
            path { d: "M9 9h.01" }
            path { d: "M15 9h.01" }
            path { d: "M16 5h6" }
            path { d: "M19 2v6" }
        },
        I::Image => rsx! {
            rect { x: "3", y: "3", width: "18", height: "18", rx: "2" }
            circle { cx: "9", cy: "9", r: "2" }
            path { d: "m21 15-3.086-3.086a2 2 0 0 0-2.828 0L6 21" }
        },
        I::Paperclip => rsx! {
            path { d: "m21.44 11.05-9.19 9.19a6 6 0 0 1-8.49-8.49l8.57-8.57A4 4 0 1 1 18 8.84l-8.59 8.57a2 2 0 0 1-2.83-2.83l8.49-8.48" }
        },
        I::Send => rsx! {
            path { d: "M3.714 3.048a.498.498 0 0 0-.683.627l2.843 7.627a2 2 0 0 1 0 1.396l-2.842 7.627a.498.498 0 0 0 .682.627l18-8.5a.5.5 0 0 0 0-.904z" }
            path { d: "M6 12h16" }
        },
        I::Pin => rsx! {
            path { d: "M12 17v5" }
            path { d: "M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z" }
        },
        I::PinOff => rsx! {
            path { d: "M12 17v5" }
            path { d: "M15 9.34V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H7.89" }
            path { d: "m2 2 20 20" }
            path { d: "M9 9v1.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h11" }
        },
        I::Bell => rsx! {
            path { d: "M10.268 21a2 2 0 0 0 3.464 0" }
            path { d: "M3.262 15.326A1 1 0 0 0 4 17h16a1 1 0 0 0 .74-1.673C19.41 13.956 18 12.499 18 8A6 6 0 0 0 6 8c0 4.499-1.411 5.956-2.738 7.326" }
        },
        I::BellOff => rsx! {
            path { d: "M8.7 3A6 6 0 0 1 18 8a21.3 21.3 0 0 0 .6 5" }
            path { d: "M17 17H3s3-2 3-9a4.67 4.67 0 0 1 .3-1.7" }
            path { d: "M10.3 21a1.94 1.94 0 0 0 3.4 0" }
            path { d: "m2 2 20 20" }
        },
        I::Reply => rsx! {
            path { d: "m9 17-5-5 5-5" }
            path { d: "M20 18v-2a4 4 0 0 0-4-4H4" }
        },
        I::Forward => rsx! {
            path { d: "m15 17 5-5-5-5" }
            path { d: "M4 18v-2a4 4 0 0 1 4-4h12" }
        },
        I::AtSign => rsx! {
            circle { cx: "12", cy: "12", r: "4" }
            path { d: "M16 8v5a3 3 0 0 0 6 0v-1a10 10 0 1 0-4 8" }
        },
        I::More => rsx! {
            circle { cx: "12", cy: "12", r: "1" }
            circle { cx: "19", cy: "12", r: "1" }
            circle { cx: "5", cy: "12", r: "1" }
        },
        I::Trash => rsx! {
            path { d: "M3 6h18" }
            path { d: "M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6" }
            path { d: "M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2" }
        },
        I::Undo => rsx! {
            path { d: "M9 14 4 9l5-5" }
            path { d: "M4 9h10.5a5.5 5.5 0 0 1 5.5 5.5a5.5 5.5 0 0 1-5.5 5.5H11" }
        },
        I::File => rsx! {
            path { d: "M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z" }
            path { d: "M14 2v4a2 2 0 0 0 2 2h4" }
            path { d: "M10 9H8" }
            path { d: "M16 13H8" }
            path { d: "M16 17H8" }
        },
        I::Play => rsx! {
            path { d: "M6 3l14 9-14 9V3z" }
        },
        I::Link => rsx! {
            path { d: "M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71" }
            path { d: "M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71" }
        },
        I::X => rsx! {
            path { d: "M18 6 6 18" }
            path { d: "m6 6 12 12" }
        },
        I::Check => rsx! {
            path { d: "M20 6 9 17l-5-5" }
        },
        I::CheckCheck => rsx! {
            path { d: "M18 6 7 17l-5-5" }
            path { d: "m22 10-7.5 7.5L13 16" }
        },
        I::Clock => rsx! {
            circle { cx: "12", cy: "12", r: "10" }
            path { d: "M12 6v6l4 2" }
        },
        I::Alert => rsx! {
            circle { cx: "12", cy: "12", r: "10" }
            path { d: "M12 8v4" }
            path { d: "M12 16h.01" }
        },
        I::LogOut => rsx! {
            path { d: "M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4" }
            path { d: "m16 17 5-5-5-5" }
            path { d: "M21 12H9" }
        },
        I::WifiOff => rsx! {
            path { d: "M12 20h.01" }
            path { d: "M8.5 16.429a5 5 0 0 1 7 0" }
            path { d: "M5 12.859a10 10 0 0 1 5.17-2.69" }
            path { d: "M19 12.859a10 10 0 0 0-2.007-1.523" }
            path { d: "M2 8.82a15 15 0 0 1 4.177-2.643" }
            path { d: "M22 8.82a15 15 0 0 0-11.288-3.764" }
            path { d: "m2 2 20 20" }
        },
        I::Download => rsx! {
            path { d: "M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" }
            path { d: "m7 10 5 5 5-5" }
            path { d: "M12 15V3" }
        },
        I::Refresh => rsx! {
            path { d: "M21 12a9 9 0 1 1-9-9c2.52 0 4.93 1 6.74 2.74L21 8" }
            path { d: "M21 3v5h-5" }
        },
        I::Shield => rsx! {
            path { d: "M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z" }
            path { d: "m9 12 2 2 4-4" }
        },
        I::Smartphone => rsx! {
            rect { x: "5", y: "2", width: "14", height: "20", rx: "2" }
            path { d: "M12 18h.01" }
        },
        I::Spinner => rsx! {
            path { d: "M21 12a9 9 0 1 1-6.219-8.56" }
        },
        I::Sticker => rsx! {
            path { d: "M15.5 3H5a2 2 0 0 0-2 2v14c0 1.1.9 2 2 2h14a2 2 0 0 0 2-2V8.5L15.5 3Z" }
            path { d: "M15 3v4a2 2 0 0 0 2 2h4" }
            path { d: "M8 13h.01" }
            path { d: "M16 13h.01" }
            path { d: "M10 16s.8 1 2 1c1.3 0 2-1 2-1" }
        },
        I::ChevronLeft => rsx! {
            path { d: "m15 18-6-6 6-6" }
        },
        I::ChevronRight => rsx! {
            path { d: "m9 18 6-6-6-6" }
        },
        I::ChevronDown => rsx! {
            path { d: "m6 9 6 6 6-6" }
        },
        I::ChevronUp => rsx! {
            path { d: "m18 15-6-6-6 6" }
        },
        I::Pencil => rsx! {
            path { d: "M21.174 6.812a1 1 0 0 0-3.986-3.987L3.842 16.174a2 2 0 0 0-.5.83l-1.321 4.352a.5.5 0 0 0 .623.622l4.353-1.32a2 2 0 0 0 .83-.497z" }
            path { d: "m15 5 4 4" }
        },
        I::UserMinus => rsx! {
            path { d: "M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2" }
            circle { cx: "9", cy: "7", r: "4" }
            path { d: "M22 11h-6" }
        },
        I::UserCheck => rsx! {
            path { d: "M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2" }
            circle { cx: "9", cy: "7", r: "4" }
            path { d: "m16 11 2 2 4-4" }
        },
        I::Sun => rsx! {
            circle { cx: "12", cy: "12", r: "4" }
            path { d: "M12 2v2" }
            path { d: "M12 20v2" }
            path { d: "m4.93 4.93 1.41 1.41" }
            path { d: "m17.66 17.66 1.41 1.41" }
            path { d: "M2 12h2" }
            path { d: "M20 12h2" }
            path { d: "m6.34 17.66-1.41 1.41" }
            path { d: "m19.07 4.93-1.41 1.41" }
        },
        I::Moon => rsx! {
            path { d: "M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z" }
        },
        I::Monitor => rsx! {
            rect { x: "2", y: "3", width: "20", height: "14", rx: "2" }
            path { d: "M8 21h8" }
            path { d: "M12 17v4" }
        },
        I::HardDrive => rsx! {
            path { d: "M22 12H2" }
            path { d: "M5.45 5.11 2 12v6a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-6l-3.45-6.89A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11z" }
            path { d: "M6 16h.01" }
            path { d: "M10 16h.01" }
        },
        I::Keyboard => rsx! {
            rect { x: "2", y: "4", width: "20", height: "16", rx: "2" }
            path { d: "M6 8h.01" }
            path { d: "M10 8h.01" }
            path { d: "M14 8h.01" }
            path { d: "M18 8h.01" }
            path { d: "M8 12h.01" }
            path { d: "M12 12h.01" }
            path { d: "M16 12h.01" }
            path { d: "M7 16h10" }
        },
        I::Phone => rsx! {
            path { d: "M22 16.92v3a2 2 0 0 1-2.18 2 19.79 19.79 0 0 1-8.63-3.07 19.5 19.5 0 0 1-6-6 19.79 19.79 0 0 1-3.07-8.67A2 2 0 0 1 4.11 2h3a2 2 0 0 1 2 1.72 12.84 12.84 0 0 0 .7 2.81 2 2 0 0 1-.45 2.11L8.09 9.91a16 16 0 0 0 6 6l1.27-1.27a2 2 0 0 1 2.11-.45 12.84 12.84 0 0 0 2.81.7A2 2 0 0 1 22 16.92z" }
        },
        I::ExternalLink => rsx! {
            path { d: "M15 3h6v6" }
            path { d: "M10 14 21 3" }
            path { d: "M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6" }
        },
        I::Info => rsx! {
            circle { cx: "12", cy: "12", r: "10" }
            path { d: "M12 16v-4" }
            path { d: "M12 8h.01" }
        },
    };
    let spin = if name == I::Spinner {
        "animate-spin"
    } else {
        ""
    };
    rsx! {
        svg {
            class: "shrink-0 {spin} {class}",
            width: "{size}",
            height: "{size}",
            view_box: "0 0 24 24",
            fill: "none",
            stroke: "currentColor",
            stroke_width: "{stroke}",
            stroke_linecap: "round",
            stroke_linejoin: "round",
            {body}
        }
    }
}
