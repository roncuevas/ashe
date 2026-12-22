use std::sync::OnceLock;

static ABI_VERSION: OnceLock<u32> = OnceLock::new();

#[unsafe(no_mangle)]
pub extern "C" fn ashe_io_bridge_abi_version() -> u32 {
    *ABI_VERSION.get_or_init(|| 1)
}
