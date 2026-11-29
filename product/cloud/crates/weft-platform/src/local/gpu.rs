//! The host's GPUs as devices of class `gpu` (`story:node-gpu-facts`), read without root from what
//! the host offers: `nvidia-smi --query-gpu` where it runs, otherwise the PCI display devices
//! under `/sys/bus/pci/devices`. Each reader takes its input as data, the text `nvidia-smi`
//! printed or a root directory that holds `sys/bus/pci/devices`, so a test feeds recorded
//! output; [`observe`] is the one function that reads this host.
//!
//! - `nvidia-smi` gives each GPU's UUID (its hardware id), name (its model), total memory (MiB)
//!   and driver version; the vendor is `NVIDIA`.
//! - sysfs gives each device of PCI class `0x03` (display controller: VGA, XGA, 3D, other) with
//!   its PCI address (its hardware id), vendor id and device id: the vendor is named for the ids
//!   of [`VENDORS`] and is the id itself for any other, the model is `<vendor id>:<device id>` as
//!   `lspci -n` writes it, and memory and driver version are not known.
//!
//! A host with no GPU has none; a missing, failing or silent `nvidia-smi` is not an error, it
//! leaves the answer to sysfs. On a host where `nvidia-smi` lists GPUs, sysfs is not read, so a
//! display device of another vendor beside them is not reported.

use std::ffi::OsStr;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::node::Device;

/// The class of every device these readers answer (`weft.inventory.Device.class_name`).
pub const CLASS: &str = "gpu";

/// The arguments of the `nvidia-smi` query [`from_nvidia_smi`] reads.
pub const NVIDIA_SMI_QUERY: [&str; 2] = [
    "--query-gpu=uuid,name,memory.total,driver_version",
    "--format=csv,noheader,nounits",
];

/// How long [`observe`] waits for `nvidia-smi`; a driver that hangs it leaves the answer to sysfs.
pub const NVIDIA_SMI_TIMEOUT: Duration = Duration::from_secs(10);

/// The vendors sysfs names by their PCI vendor id.
pub const VENDORS: [(u16, &str); 3] = [(0x10de, "NVIDIA"), (0x1002, "AMD"), (0x8086, "Intel")];

/// The GPUs of this host: [`read`] of what `nvidia-smi` printed (when it runs on the `PATH` within
/// [`NVIDIA_SMI_TIMEOUT`]) and of the root directory `/`.
pub fn observe() -> Vec<Device> {
    let output = nvidia_smi(OsStr::new("nvidia-smi"), NVIDIA_SMI_TIMEOUT);
    read(output.as_deref(), Path::new("/"))
}

/// The GPUs of `nvidia_smi`, the text the query printed, when it lists any; otherwise those of the
/// sysfs tree under `root`.
pub fn read(nvidia_smi: Option<&str>, root: &Path) -> Vec<Device> {
    let listed = nvidia_smi.map(from_nvidia_smi).unwrap_or_default();
    if listed.is_empty() {
        from_sysfs(root)
    } else {
        listed
    }
}

/// The GPUs the text of `nvidia-smi` with [`NVIDIA_SMI_QUERY`] lists, one per line of four
/// comma-separated fields: UUID, name, total memory in MiB and driver version. A field
/// `nvidia-smi` withholds (`[N/A]`, `[Not Supported]`, empty) is `None`; a line that is not four
/// fields with a UUID, such as an error message, is no GPU.
pub fn from_nvidia_smi(text: &str) -> Vec<Device> {
    text.lines().filter_map(nvidia_smi_line).collect()
}

fn nvidia_smi_line(line: &str) -> Option<Device> {
    let fields: Vec<&str> = line.split(',').map(str::trim).collect();
    let [uuid, name @ .., memory, driver] = fields.as_slice() else {
        return None;
    };
    if name.is_empty() || !uuid.starts_with("GPU-") {
        return None;
    }
    let given =
        |value: &str| (!value.is_empty() && !value.starts_with('[')).then(|| value.to_owned());
    Some(Device {
        class_name: CLASS.to_owned(),
        hardware_id: (*uuid).to_owned(),
        vendor: "NVIDIA".to_owned(),
        model: name.join(","),
        memory_bytes: memory
            .parse::<u64>()
            .ok()
            .and_then(|mib| mib.checked_mul(1024 * 1024)),
        driver_version: given(driver),
    })
}

/// The display devices (PCI class `0x03`) under `root/sys/bus/pci/devices`, in the order of their
/// PCI addresses. A root without that directory, or a device whose `class`, `vendor` or `device`
/// file does not read as hex, has none.
pub fn from_sysfs(root: &Path) -> Vec<Device> {
    let Ok(entries) = std::fs::read_dir(root.join("sys/bus/pci/devices")) else {
        return Vec::new();
    };
    let mut devices: Vec<Device> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            let class = hex(&path.join("class"))?;
            if class >> 16 != 0x03 {
                return None;
            }
            let vendor = u16::try_from(hex(&path.join("vendor"))?).ok()?;
            let device = u16::try_from(hex(&path.join("device"))?).ok()?;
            let name = VENDORS
                .iter()
                .find(|(id, _)| *id == vendor)
                .map_or_else(|| format!("{vendor:#06x}"), |(_, name)| (*name).to_owned());
            Some(Device {
                class_name: CLASS.to_owned(),
                hardware_id: entry.file_name().to_string_lossy().into_owned(),
                vendor: name,
                model: format!("{vendor:04x}:{device:04x}"),
                memory_bytes: None,
                driver_version: None,
            })
        })
        .collect();
    devices.sort_by(|a, b| a.hardware_id.cmp(&b.hardware_id));
    devices
}

/// The number the sysfs file at `path` holds as hex with `0x`.
fn hex(path: &Path) -> Option<u32> {
    let text = std::fs::read_to_string(path).ok()?;
    let digits = text.trim().strip_prefix("0x")?;
    u32::from_str_radix(digits, 16).ok()
}

/// What `program` printed on its standard output with [`NVIDIA_SMI_QUERY`], when it started,
/// ended with code 0 within `timeout` and printed UTF-8; `None` otherwise (a missing program among
/// them), and a program still running at `timeout` is killed.
pub fn nvidia_smi(program: &OsStr, timeout: Duration) -> Option<String> {
    let mut child = Command::new(program)
        .args(NVIDIA_SMI_QUERY)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        stdout.read_to_end(&mut bytes).map(|_| bytes)
    });
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if start.elapsed() < timeout => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let bytes = reader.join().ok()?.ok()?;
    if !status?.success() {
        return None;
    }
    String::from_utf8(bytes).ok()
}
