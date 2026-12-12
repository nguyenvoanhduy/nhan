//! MockBackend: dữ liệu giả cho bản web (stub — Phase 4 đang làm).

use futures_channel::mpsc::UnboundedReceiver;
use shared::model::{Conversation, Group, Message, ThreadKind, User};

use super::{AppEvent, BResult, Backend, BoxFut, Cursor, QrError, QrStatus};

const TODO: &str = "chưa làm";

#[derive(Default)]
pub struct MockBackend;

impl MockBackend {
    pub fn new() -> Self {
        Self
    }
}
impl Backend for MockBackend {
    fn events(&self) -> UnboundedReceiver<AppEvent> {
        futures_channel::mpsc::unbounded().1
    }
    fn restore(&self) -> BoxFut<'_, BResult<bool>> {
        Box::pin(async { Ok(false) })
    }
    fn login_qr(&self, _on_status: Box<dyn FnMut(QrStatus)>) -> BoxFut<'_, Result<(), QrError>> {
        Box::pin(async { Err(QrError::Other(TODO.into())) })
    }
    fn logout(&self, _wipe_data: bool) -> BoxFut<'_, BResult<()>> {
        Box::pin(async { Ok(()) })
    }
    fn own_id(&self) -> Option<String> {
        None
    }
    fn conversations(&self) -> BResult<Vec<Conversation>> {
        Ok(Vec::new())
    }
    fn messages(&self, _t: &str, _b: Option<&Cursor>, _l: usize) -> BResult<Vec<Message>> {
        Ok(Vec::new())
    }
    fn user(&self, _id: &str) -> Option<User> {
        None
    }
    fn friends(&self) -> BResult<Vec<User>> {
        Ok(Vec::new())
    }
    fn groups(&self) -> BResult<Vec<Group>> {
        Ok(Vec::new())
    }
    fn search(&self, _q: &str, _l: usize) -> BResult<Vec<Message>> {
        Ok(Vec::new())
    }
    fn set_open_thread(&self, _t: Option<&str>) {}
    fn send_text(
        &self,
        _t: &str,
        _k: ThreadKind,
        _x: &str,
        _q: Option<Message>,
    ) -> BoxFut<'_, BResult<Message>> {
        Box::pin(async { Err(TODO.into()) })
    }
    fn react(&self, _m: Message, _e: &str) -> BoxFut<'_, BResult<()>> {
        Box::pin(async { Err(TODO.into()) })
    }
    fn recall(&self, _m: Message) -> BoxFut<'_, BResult<()>> {
        Box::pin(async { Err(TODO.into()) })
    }
    fn delete_for_me(&self, _m: Message) -> BoxFut<'_, BResult<()>> {
        Box::pin(async { Err(TODO.into()) })
    }
    fn send_typing(&self, _t: &str, _k: ThreadKind) -> BoxFut<'_, BResult<()>> {
        Box::pin(async { Ok(()) })
    }
    fn set_pinned(&self, _t: &str, _k: ThreadKind, _p: bool) -> BoxFut<'_, BResult<()>> {
        Box::pin(async { Err(TODO.into()) })
    }
}
