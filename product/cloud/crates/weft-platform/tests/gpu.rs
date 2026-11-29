//! The host's GPUs as devices of class `gpu` (`story:node-gpu-facts`, acceptance 1): the two
//! readers of `weft_platform::local::gpu` take their input as data, the text `nvidia-smi
//! --query-gpu` printed and a root directory that holds `sys/bus/pci/devices`. Every input here
//! is recorded or written into a directory of this test run under `CARGO_TARGET_TMPDIR`; no case
//! needs a GPU on the machine that runs it, and none runs `nvidia-smi`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use weft_platform::local::gpu;
use weft_platform::node::Device;

/// `nvidia-smi --query-gpu=uuid,name,memory.total,driver_version --format=csv,noheader,nounits`
/// on a host with one GPU.
const ONE_GPU: &str =
    "GPU-6f1c2a4e-0b7d-4c55-9a43-2d8e5b1f0c11, NVIDIA GeForce RTX 3090, 24576, 550.54.14\n";

/// The same query on a host with two GPUs; the second withholds its memory (`[N/A]`).
const TWO_GPUS: &str = "\
GPU-0a1b2c3d-1111-2222-3333-444455556666, NVIDIA A100-SXM4-80GB, 81920, 535.161.08
GPU-7e8f9a0b-aaaa-bbbb-cccc-ddddeeeeffff, NVIDIA H100 80GB HBM3, [N/A], 535.161.08
";

/// A new, empty directory of this test process, under `CARGO_TARGET_TMPDIR`.
fn dir() -> PathBuf {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "gpu{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).expect("the directory is made");
    path
}

/// Writes one PCI device under `root/sys/bus/pci/devices/<address>` with its `class`, `vendor` and
/// `device` files, as the kernel writes them (hex with `0x`, one line).
fn pci(root: &Path, address: &str, class: &str, vendor: &str, device: &str) {
    let path = root.join("sys/bus/pci/devices").join(address);
    std::fs::create_dir_all(&path).expect("the device directory is made");
    for (name, value) in [("class", class), ("vendor", vendor), ("device", device)] {
        std::fs::write(path.join(name), format!("{value}\n")).expect("a sysfs file is written");
    }
}

/// A recorded sysfs tree of a host with no display device: a network controller, a host bridge
/// and an NVMe controller.
fn no_gpu_tree() -> PathBuf {
    let root = dir();
    pci(&root, "0000:00:00.0", "0x060000", "0x8086", "0x4660");
    pci(&root, "0000:02:00.0", "0x020000", "0x8086", "0x125c");
    pci(&root, "0000:03:00.0", "0x010802", "0x144d", "0xa80a");
    root
}

fn gpu(
    hardware_id: &str,
    vendor: &str,
    model: &str,
    memory_bytes: Option<u64>,
    driver_version: Option<&str>,
) -> Device {
    Device {
        class_name: "gpu".to_owned(),
        hardware_id: hardware_id.to_owned(),
        vendor: vendor.to_owned(),
        model: model.to_owned(),
        memory_bytes,
        driver_version: driver_version.map(str::to_owned),
    }
}

const MIB: u64 = 1024 * 1024;

#[test]
fn one_gpu_of_nvidia_smi_is_one_device_of_class_gpu() {
    assert_eq!(
        gpu::from_nvidia_smi(ONE_GPU),
        vec![gpu(
            "GPU-6f1c2a4e-0b7d-4c55-9a43-2d8e5b1f0c11",
            "NVIDIA",
            "NVIDIA GeForce RTX 3090",
            Some(24576 * MIB),
            Some("550.54.14"),
        )]
    );
}

#[test]
fn two_gpus_of_nvidia_smi_are_two_devices_and_a_withheld_memory_is_none() {
    assert_eq!(
        gpu::from_nvidia_smi(TWO_GPUS),
        vec![
            gpu(
                "GPU-0a1b2c3d-1111-2222-3333-444455556666",
                "NVIDIA",
                "NVIDIA A100-SXM4-80GB",
                Some(81920 * MIB),
                Some("535.161.08"),
            ),
            gpu(
                "GPU-7e8f9a0b-aaaa-bbbb-cccc-ddddeeeeffff",
                "NVIDIA",
                "NVIDIA H100 80GB HBM3",
                None,
                Some("535.161.08"),
            ),
        ]
    );
}

#[test]
fn empty_or_broken_nvidia_smi_output_is_no_device() {
    assert_eq!(gpu::from_nvidia_smi(""), Vec::new());
    assert_eq!(gpu::from_nvidia_smi("\n\n"), Vec::new());
    assert_eq!(
        gpu::from_nvidia_smi(
            "NVIDIA-SMI has failed because it couldn't communicate with the NVIDIA driver.\n"
        ),
        Vec::new()
    );
}

#[test]
fn a_sysfs_tree_with_no_display_device_is_no_device() {
    assert_eq!(gpu::from_sysfs(&no_gpu_tree()), Vec::new());
}

#[test]
fn a_root_without_a_pci_bus_is_no_device() {
    assert_eq!(gpu::from_sysfs(&dir()), Vec::new());
}

#[test]
fn display_devices_of_sysfs_are_gpus_with_vendor_and_device_id_and_no_memory() {
    let root = no_gpu_tree();
    // A VGA controller (0x0300) and a 3D controller (0x0302), in reverse address order.
    pci(&root, "0000:c1:00.0", "0x030200", "0x1002", "0x74a1");
    pci(&root, "0000:01:00.0", "0x030000", "0x10de", "0x2204");
    assert_eq!(
        gpu::from_sysfs(&root),
        vec![
            gpu("0000:01:00.0", "NVIDIA", "10de:2204", None, None),
            gpu("0000:c1:00.0", "AMD", "1002:74a1", None, None),
        ]
    );
}

#[test]
fn a_display_device_of_an_unknown_vendor_names_its_vendor_id() {
    let root = dir();
    pci(&root, "0000:05:00.0", "0x030000", "0x1a03", "0x2000");
    assert_eq!(
        gpu::from_sysfs(&root),
        vec![gpu("0000:05:00.0", "0x1a03", "1a03:2000", None, None)]
    );
}

#[test]
fn nvidia_smi_output_wins_over_sysfs_and_without_it_sysfs_answers() {
    let root = dir();
    pci(&root, "0000:01:00.0", "0x030000", "0x10de", "0x2204");
    let from_smi = gpu::read(Some(ONE_GPU), &root);
    assert_eq!(from_smi, gpu::from_nvidia_smi(ONE_GPU));
    assert_eq!(
        gpu::read(None, &root),
        vec![gpu("0000:01:00.0", "NVIDIA", "10de:2204", None, None)]
    );
    // nvidia-smi that ran but listed no GPU (a driver that failed) leaves the answer to sysfs.
    assert_eq!(gpu::read(Some(""), &root), gpu::read(None, &root));
    assert_eq!(gpu::read(None, &no_gpu_tree()), Vec::new());
}

#[test]
fn a_missing_nvidia_smi_is_no_output_and_not_an_error() {
    let missing = dir().join("nvidia-smi");
    assert_eq!(
        gpu::nvidia_smi(missing.as_os_str(), Duration::from_secs(5)),
        None
    );
}

#[test]
fn nvidia_smi_answers_what_the_program_printed_with_the_query_and_nothing_when_it_fails() {
    // `echo` stands in for nvidia-smi: it prints the query's arguments and ends with code 0.
    let printed = gpu::nvidia_smi("echo".as_ref(), Duration::from_secs(5));
    assert_eq!(
        printed.as_deref(),
        Some("--query-gpu=uuid,name,memory.total,driver_version --format=csv,noheader,nounits\n")
    );
    assert_eq!(
        gpu::from_nvidia_smi(&printed.unwrap_or_default()),
        Vec::new()
    );
    // `false` ends with code 1: no output, as from a driver that is not loaded.
    assert_eq!(
        gpu::nvidia_smi("false".as_ref(), Duration::from_secs(5)),
        None
    );
}
