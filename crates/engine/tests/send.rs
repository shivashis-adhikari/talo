/// The app keeps files open while people work, so they have to be able to move between threads.
#[test]
fn open_files_can_be_shared_between_threads() {
    fn check<T: Send>() {}
    check::<talo_engine::File>();
}
