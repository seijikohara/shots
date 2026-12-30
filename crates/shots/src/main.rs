//! A screenshot and annotation app for Macs with Apple silicon.

use shots_macos::ImageAllocator;

#[global_allocator]
static ALLOCATOR: ImageAllocator = ImageAllocator;

fn main() {
    env_logger::init();
    shots::run();
}
