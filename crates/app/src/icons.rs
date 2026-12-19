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
    Camera,
    Chart,
    MapPin,
    Alarm,
    IdCard,
    Crown,
    ShieldCheck,
    Tag,
    Ban,
    Copy,
    Note,
    Lock,
    Plus,
    FolderOpen,
    Calendar,
    Sliders,
    Board,
    UserX,
    User,
    Pause,
    Mic,
    Hourglass,
    Archive,
    ArchiveRestore,
    Eye,
    EyeOff,
    Code,
    MessageDot,
    List,
    ListOrdered,
    Zap,
    LogIn,
    Repeat,
    Flag,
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
        I::Pause => rsx! {
            rect { x: "6", y: "4", width: "4", height: "16", rx: "1" }
            rect { x: "14", y: "4", width: "4", height: "16", rx: "1" }
        },
        I::Mic => rsx! {
            path { d: "M12 2a3 3 0 0 0-3 3v7a3 3 0 0 0 6 0V5a3 3 0 0 0-3-3Z" }
            path { d: "M19 10v2a7 7 0 0 1-14 0v-2" }
            path { d: "M12 19v3" }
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
        I::Camera => rsx! {
            path { d: "M14.5 4h-5L7 7H4a2 2 0 0 0-2 2v9a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2V9a2 2 0 0 0-2-2h-3l-2.5-3z" }
            circle { cx: "12", cy: "13", r: "3" }
        },
        I::Chart => rsx! {
            path { d: "M18 20V10" }
            path { d: "M12 20V4" }
            path { d: "M6 20v-6" }
        },
        I::MapPin => rsx! {
            path { d: "M20 10c0 4.993-5.539 10.193-7.399 11.799a1 1 0 0 1-1.202 0C9.539 20.193 4 14.993 4 10a8 8 0 0 1 16 0" }
            circle { cx: "12", cy: "10", r: "3" }
        },
        I::Alarm => rsx! {
            circle { cx: "12", cy: "13", r: "8" }
            path { d: "M12 9v4l2 2" }
            path { d: "M5 3 2 6" }
            path { d: "m22 6-3-3" }
            path { d: "M6.38 18.7 4 21" }
            path { d: "M17.64 18.67 20 21" }
        },
        I::IdCard => rsx! {
            path { d: "M16 2v2" }
            path { d: "M7 22v-2a2 2 0 0 1 2-2h6a2 2 0 0 1 2 2v2" }
            path { d: "M8 2v2" }
            circle { cx: "12", cy: "11", r: "3" }
            rect { x: "3", y: "4", width: "18", height: "18", rx: "2" }
        },
        I::Crown => rsx! {
            path { d: "M11.562 3.266a.5.5 0 0 1 .876 0L15.39 8.87a1 1 0 0 0 1.516.294L21.183 5.5a.5.5 0 0 1 .798.519l-2.834 10.246a1 1 0 0 1-.956.734H5.81a1 1 0 0 1-.957-.734L2.02 6.02a.5.5 0 0 1 .798-.519l4.276 3.664a1 1 0 0 0 1.516-.294z" }
            path { d: "M5 21h14" }
        },
        I::ShieldCheck => rsx! {
            path { d: "M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z" }
            path { d: "m9 12 2 2 4-4" }
        },
        I::Tag => rsx! {
            path { d: "M12.586 2.586A2 2 0 0 0 11.172 2H4a2 2 0 0 0-2 2v7.172a2 2 0 0 0 .586 1.414l8.704 8.704a2.426 2.426 0 0 0 3.42 0l6.58-6.58a2.426 2.426 0 0 0 0-3.42z" }
            circle { cx: "7.5", cy: "7.5", r: ".5", fill: "currentColor" }
        },
        I::Ban => rsx! {
            circle { cx: "12", cy: "12", r: "10" }
            path { d: "m4.9 4.9 14.2 14.2" }
        },
        I::Copy => rsx! {
            rect { x: "8", y: "8", width: "14", height: "14", rx: "2" }
            path { d: "M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2" }
        },
        I::Note => rsx! {
            path { d: "M16 3H5a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2V8Z" }
            path { d: "M15 3v4a2 2 0 0 0 2 2h4" }
        },
        I::Lock => rsx! {
            rect { x: "3", y: "11", width: "18", height: "11", rx: "2" }
            path { d: "M7 11V7a5 5 0 0 1 10 0v4" }
        },
        I::Plus => rsx! {
            path { d: "M5 12h14" }
            path { d: "M12 5v14" }
        },
        I::FolderOpen => rsx! {
            path { d: "m6 14 1.5-2.9A2 2 0 0 1 9.24 10H20a2 2 0 0 1 1.94 2.5l-1.54 6a2 2 0 0 1-1.95 1.5H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H18a2 2 0 0 1 2 2v2" }
        },
        I::Calendar => rsx! {
            path { d: "M8 2v4" }
            path { d: "M16 2v4" }
            rect { x: "3", y: "4", width: "18", height: "18", rx: "2" }
            path { d: "M3 10h18" }
        },
        I::Sliders => rsx! {
            path { d: "M21 4h-7" }
            path { d: "M10 4H3" }
            path { d: "M21 12h-9" }
            path { d: "M8 12H3" }
            path { d: "M21 20h-5" }
            path { d: "M12 20H3" }
            path { d: "M14 2v4" }
            path { d: "M8 10v4" }
            path { d: "M16 18v4" }
        },
        I::Board => rsx! {
            rect { x: "8", y: "2", width: "8", height: "4", rx: "1" }
            path { d: "M16 4h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h2" }
            path { d: "M12 11h4" }
            path { d: "M12 16h4" }
            path { d: "M8 11h.01" }
            path { d: "M8 16h.01" }
        },
        I::UserX => rsx! {
            path { d: "M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2" }
            circle { cx: "9", cy: "7", r: "4" }
            path { d: "m17 8 5 5" }
            path { d: "m22 8-5 5" }
        },
        I::User => rsx! {
            path { d: "M19 21v-2a4 4 0 0 0-4-4H9a4 4 0 0 0-4 4v2" }
            circle { cx: "12", cy: "7", r: "4" }
        },
        I::Hourglass => rsx! {
            path { d: "M5 22h14" }
            path { d: "M5 2h14" }
            path { d: "M17 22v-4.172a2 2 0 0 0-.586-1.414L12 12l-4.414 4.414A2 2 0 0 0 7 17.828V22" }
            path { d: "M7 2v4.172a2 2 0 0 0 .586 1.414L12 12l4.414-4.414A2 2 0 0 0 17 6.172V2" }
        },
        I::Archive => rsx! {
            rect { width: "20", height: "5", x: "2", y: "3", rx: "1" }
            path { d: "M4 8v11a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8" }
            path { d: "M10 12h4" }
        },
        I::ArchiveRestore => rsx! {
            rect { width: "20", height: "5", x: "2", y: "3", rx: "1" }
            path { d: "M4 8v11a2 2 0 0 0 2 2h2" }
            path { d: "M20 8v11a2 2 0 0 1-2 2h-2" }
            path { d: "m9 15 3-3 3 3" }
            path { d: "M12 12v9" }
        },
        I::Code => rsx! {
            polyline { points: "16 18 22 12 16 6" }
            polyline { points: "8 6 2 12 8 18" }
        },
        I::Eye => rsx! {
            path { d: "M2.062 12.348a1 1 0 0 1 0-.696 10.75 10.75 0 0 1 19.876 0 1 1 0 0 1 0 .696 10.75 10.75 0 0 1-19.876 0" }
            circle { cx: "12", cy: "12", r: "3" }
        },
        I::EyeOff => rsx! {
            path { d: "M10.733 5.076a10.744 10.744 0 0 1 11.205 6.575 1 1 0 0 1 0 .696 10.747 10.747 0 0 1-1.444 2.49" }
            path { d: "M14.084 14.158a3 3 0 0 1-4.242-4.242" }
            path { d: "M17.479 17.499a10.75 10.75 0 0 1-15.417-5.151 1 1 0 0 1 0-.696 10.75 10.75 0 0 1 4.446-5.143" }
            path { d: "m2 2 20 20" }
        },
        I::MessageDot => rsx! {
            path { d: "M11.7 3H5a2 2 0 0 0-2 2v16l4-4h12a2 2 0 0 0 2-2v-2.7" }
            circle { cx: "18", cy: "6", r: "3" }
        },
        I::List => rsx! {
            path { d: "M3 12h.01" }
            path { d: "M3 18h.01" }
            path { d: "M3 6h.01" }
            path { d: "M8 12h13" }
            path { d: "M8 18h13" }
            path { d: "M8 6h13" }
        },
        I::ListOrdered => rsx! {
            path { d: "M10 12h11" }
            path { d: "M10 18h11" }
            path { d: "M10 6h11" }
            path { d: "M4 10h2" }
            path { d: "M4 6h1v4" }
            path { d: "M6 18H4c0-1 2-2 2-3s-1-1.5-2-1" }
        },
        I::Zap => rsx! {
            path { d: "M4 14a1 1 0 0 1-.78-1.63l9.9-10.2a.5.5 0 0 1 .86.46l-1.92 6.02A1 1 0 0 0 13 10h7a1 1 0 0 1 .78 1.63l-9.9 10.2a.5.5 0 0 1-.86-.46l1.92-6.02A1 1 0 0 0 11 14z" }
        },
        I::LogIn => rsx! {
            path { d: "M15 3h4a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2h-4" }
            path { d: "m10 17 5-5-5-5" }
            path { d: "M15 12H3" }
        },
        I::Repeat => rsx! {
            path { d: "m17 2 4 4-4 4" }
            path { d: "M3 11v-1a4 4 0 0 1 4-4h14" }
            path { d: "m7 22-4-4 4-4" }
            path { d: "M21 13v1a4 4 0 0 1-4 4H3" }
        },
        I::Flag => rsx! {
            path { d: "M4 15s1-1 4-1 5 2 8 2 4-1 4-1V3s-1 1-4 1-5-2-8-2-4 1-4 1z" }
            path { d: "M4 22v-7" }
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
