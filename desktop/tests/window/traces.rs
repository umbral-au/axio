if option == "--test-traces" {
    #[path = "traces/queue.rs"]
    mod queue;
    let case = std::env::var("AXIO_TRACE_CASE").unwrap();
    let data = crate::drafts::data_dir().unwrap();
    handle.update(cx, |app, _, _| app.quiet = true).unwrap();
    queue::run(handle, cx, &data, &case).await;
    eprintln!("Window script completed.");
    return;
}
