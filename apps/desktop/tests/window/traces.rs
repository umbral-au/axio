mod queue;

use super::Axio;
use gpui::{AsyncApp, WindowHandle};

pub async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let case = std::env::var("AXIO_TRACE_CASE").unwrap();
    let data = crate::drafts::data_dir().unwrap();
    handle.update(cx, |app, _, _| app.quiet = true).unwrap();
    queue::run(handle, cx, &data, &case).await;
}
