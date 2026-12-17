use rusty_alloc_api::RustyAlloc;

#[global_allocator]
static ALLOCATOR: RustyAlloc = RustyAlloc;

pub fn release_thread_frees() {
    rusty_alloc::alloc::collect(true);
}

pub fn tune() {
    #[cfg(target_os = "linux")]
    let _ = rustix::thread::disable_transparent_huge_pages(true);
}
