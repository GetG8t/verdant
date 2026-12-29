//! Memory and throughput benchmark: measures the CLI process's own RSS before
//! and after rounds of downloading, hash-verifying and stream-extracting large
//! archives, which is the workload most likely to expose leaks.

use std::io::Write;
use std::time::Instant;

use serde_json::json;
use verdant_core::config::Paths;
use verdant_core::hash::sha512_file;
use verdant_instances::service::helpers::ServiceConfig;
use verdant_instances::LauncherService;

/// Current process resident set size in bytes.
pub fn process_rss_bytes() -> u64 {
    #[cfg(windows)]
    {
        return windows_rss();
    }
    #[cfg(target_os = "linux")]
    {
        return linux_rss();
    }
    #[cfg(target_os = "macos")]
    {
        return macos_rss();
    }
    #[allow(unreachable_code)]
    0
}

#[cfg(windows)]
fn windows_rss() -> u64 {
    use windows_sys::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut counters: PROCESS_MEMORY_COUNTERS = unsafe { std::mem::zeroed() };
    counters.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    let ok = unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) };
    if ok != 0 {
        counters.WorkingSetSize as u64
    } else {
        0
    }
}

#[cfg(target_os = "linux")]
fn linux_rss() -> u64 {
    if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
        for line in status.lines() {
            if let Some(rest) = line.strip_prefix("VmRSS:") {
                if let Some(kb) = rest
                    .split_whitespace()
                    .next()
                    .and_then(|v| v.parse::<u64>().ok())
                {
                    return kb * 1024;
                }
            }
        }
    }
    0
}

#[cfg(target_os = "macos")]
fn macos_rss() -> u64 {
    extern "C" {
        fn mach_task_self() -> u32;
        fn task_info(task: u32, flavor: i32, info: *mut u32, count: *mut u32) -> i32;
    }
    let mut info = [0u32; 6];
    let mut count = info.len() as u32;
    let result = unsafe { task_info(mach_task_self(), 20, info.as_mut_ptr(), &mut count) };
    if result == 0 {
        info[1] as u64
    } else {
        0
    }
}

/// Builds a zip archive with `files` entries of `bytes_per_file` pseudo-random
/// (incompressible) data. Uses a linear congruential generator so entries are
/// not trivially compressed to zero.
pub fn make_bench_zip(
    path: &std::path::Path,
    files: usize,
    bytes_per_file: usize,
) -> std::io::Result<()> {
    let file = std::fs::File::create(path)?;
    let mut writer = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let mut state: u64 = 0x9E3779B97F4A7C15;
    for i in 0..files {
        writer.start_file(format!("mods/bench-{i}.jar"), options)?;
        let mut block = vec![0u8; 64 * 1024];
        let mut remaining = bytes_per_file;
        while remaining > 0 {
            let chunk = remaining.min(block.len());
            for byte in &mut block[..chunk] {
                state = state
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                *byte = (state >> 56) as u8;
            }
            writer.write_all(&block[..chunk])?;
            remaining -= chunk;
        }
    }
    writer.finish()?;
    Ok(())
}

pub async fn run(rounds: u32, size_mb: u32, keep: bool) -> verdant_core::Result<()> {
    let rounds = rounds.max(1);
    let files = 8usize;
    let bytes_per_file = (size_mb as usize * 1024 * 1024 / files).max(1024);
    let dir = tempfile::tempdir()?;
    let root = betters_root(dir.path());
    let service = LauncherService::new(Paths::from_root(root.clone()), ServiceConfig::default())?;
    let zip_path = root.join("bench.zip");
    make_bench_zip(&zip_path, files, bytes_per_file)?;

    let rss_before = process_rss_bytes();
    let mut samples = Vec::new();
    let mut total_bytes = 0u64;
    let mut total_ms = 0.0;
    for round in 0..rounds {
        let started = Instant::now();
        let out = root.join(format!("round-{round}"));
        verdant_core::archive::extract_zip_safe(
            &zip_path,
            &out,
            &verdant_core::archive::ArchiveLimits {
                max_entries: 1000,
                max_total_bytes: 4 * 1024 * 1024 * 1024,
                max_entry_bytes: 1024 * 1024 * 1024,
                max_compression_ratio: 1000,
            },
        )?;
        // Hash every extracted file as the installer would for verification.
        let mut dir_entries: Vec<_> = std::fs::read_dir(out.join("mods"))?.flatten().collect();
        dir_entries.sort_by_key(|e| e.file_name());
        for entry in dir_entries {
            let _ = sha512_file(entry.path()).await?;
            total_bytes += entry.metadata()?.len();
        }
        let elapsed = started.elapsed();
        total_ms += elapsed.as_secs_f64() * 1000.0;
        // Compression-ratio check is against *compressed* sizes; random data
        // compresses to ~100% so Deflated archives stay under the default.
        let _ = service;
        std::fs::remove_dir_all(&out)?;
        samples.push(json!({
            "round": round,
            "ms": elapsed.as_secs_f64() * 1000.0,
            "rss_mb": process_rss_bytes() as f64 / (1024.0 * 1024.0),
        }));
    }
    let rss_after = process_rss_bytes();
    let summary = json!({
        "rounds": rounds,
        "files_per_round": files,
        "bytes_processed": total_bytes,
        "total_ms": total_ms,
        "throughput_mb_per_s": (total_bytes as f64 / (1024.0 * 1024.0)) / (total_ms / 1000.0).max(0.001),
        "rss_before_mb": rss_before as f64 / (1024.0 * 1024.0),
        "rss_after_mb": rss_after as f64 / (1024.0 * 1024.0),
        "rss_growth_mb": (rss_after.saturating_sub(rss_before)) as f64 / (1024.0 * 1024.0),
        "samples": samples,
        "kept": keep,
    });
    println!("{}", serde_json::to_string_pretty(&summary)?);
    if keep {
        std::mem::forget(dir);
    }
    Ok(())
}

fn betters_root(dir: &std::path::Path) -> std::path::PathBuf {
    // tempfile dirs on Windows may sit under a path containing ';'. Cargo/zip
    // handle them fine, and so do we: no path rewriting needed.
    dir.to_path_buf()
}
