fn main() -> anyhow::Result<()> {
    // SAFETY: no other thread exists yet.
    unsafe { nuzky_analysis::keep_vulkan_fp32() };
    nuzky_cli::run(std::env::args().skip(1).collect())
}
