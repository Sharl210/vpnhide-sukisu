//! KernelSU/SukiSU in-kernel KPM transport (extension ABI 2).
//!
//! The descriptor is obtained by the inventory probe and kept in [`KpmClient`]
//! for that process. Calls use the extension ioctl, not KernelPatch's null-key
//! supercall.

use std::ffi::CString;
use std::io;
use std::os::fd::{AsRawFd, OwnedFd};
use std::path::Path;
use std::sync::Arc;

use crate::{KPM_NAME, Result};

const KSU_IOCTL_EXTENSION: u32 = 0xc020_4b2c;
const KSU_EXTENSION_IO: u32 = 3;
const KSU_EXTENSION_KPM: u32 = 0;
const KSU_EXTENSION_API_VERSION: u32 = 2;

const KSU_KPM_LOAD: u64 = 1;
const KSU_KPM_LIST: u64 = 4;
const KSU_KPM_CONTROL: u64 = 6;
const KSU_KPM_CONTROL_OUT: u64 = 11;

#[repr(C)]
#[derive(Default)]
struct Extension {
    id: u32,
    op: u32,
    supported: u32,
    api_version: u32,
    value: u64,
    user_ptr: u64,
}

#[repr(C)]
#[derive(Default)]
struct KpmCommand {
    control_code: u64,
    arg1: u64,
    arg2: u64,
    result_code: u64,
}

#[repr(C)]
#[derive(Default)]
struct ControlOut {
    args: u64,
    out: u64,
    outlen: u64,
}

enum CallError {
    Ioctl(io::Error),
    Result(i32),
}

fn call(fd: i32, op: u64, arg1: u64, arg2: u64) -> std::result::Result<i32, CallError> {
    let mut result = i32::MIN;
    let mut command = KpmCommand {
        control_code: op,
        arg1,
        arg2,
        result_code: (&raw mut result) as u64,
    };
    let mut extension = Extension {
        id: KSU_EXTENSION_KPM,
        op: KSU_EXTENSION_IO,
        api_version: KSU_EXTENSION_API_VERSION,
        user_ptr: (&raw mut command) as u64,
        ..Default::default()
    };
    if unsafe { libc::ioctl(fd, KSU_IOCTL_EXTENSION as _, &raw mut extension) } < 0 {
        return Err(CallError::Ioctl(io::Error::last_os_error()));
    }
    if result < 0 {
        return Err(CallError::Result(result));
    }
    Ok(result)
}

fn control_out_call(
    fd: i32,
    name: &CString,
    wire: &CString,
    output: &mut [u8],
) -> std::result::Result<i32, CallError> {
    let mut command = ControlOut {
        args: wire.as_ptr() as u64,
        out: output.as_mut_ptr() as u64,
        outlen: output.len() as u64,
    };
    call(
        fd,
        KSU_KPM_CONTROL_OUT,
        name.as_ptr() as u64,
        (&raw mut command) as u64,
    )
}

fn error_text(op: u64, failure: CallError) -> Box<dyn std::error::Error + Send + Sync> {
    match failure {
        CallError::Ioctl(io_error) => {
            format!("KSU extension ioctl failed during op {op}: {io_error}").into()
        }
        CallError::Result(result) => format!("KSU KPM op {op} returned {result}").into(),
    }
}

fn load_args(filesystem_hiding: bool) -> &'static [u8] {
    if filesystem_hiding {
        b"filesystem_hiding=1\0"
    } else {
        b""
    }
}

fn ctext(bytes: &[u8]) -> Result<&[u8]> {
    let end = bytes
        .iter()
        .position(|byte| *byte == 0)
        .ok_or("unterminated KSU KPM output")?;
    Ok(&bytes[..end])
}

pub(crate) fn list(fd: &Arc<OwnedFd>) -> Result<String> {
    let fd = fd.as_raw_fd();
    let mut buffer = [0u8; 4096];
    let result = match call(
        fd,
        KSU_KPM_LIST,
        buffer.as_mut_ptr() as u64,
        buffer.len() as u64,
    ) {
        Ok(result) => result,
        Err(failure) => return Err(error_text(KSU_KPM_LIST, failure)),
    };
    let length = result as usize;
    let bytes = if length > 0 && length <= buffer.len() && buffer[..length].contains(&0) {
        &buffer[..length]
    } else {
        buffer.as_slice()
    };
    Ok(String::from_utf8_lossy(ctext(bytes)?).into_owned())
}

fn control_out(fd: i32, wire: &str) -> std::result::Result<Vec<u8>, CallError> {
    let name = CString::new(KPM_NAME).map_err(|_| CallError::Result(-1))?;
    let wire = CString::new(wire).map_err(|_| CallError::Result(-1))?;
    let mut output = vec![0u8; 4096];
    let count = control_out_call(fd, &name, &wire, &mut output)?;
    let length = (count as usize).min(output.len());
    output.truncate(length);
    Ok(output)
}

fn control_legacy(fd: i32, wire: &str) -> std::result::Result<i32, CallError> {
    let name = CString::new(KPM_NAME).map_err(|_| CallError::Result(-1))?;
    let wire = CString::new(wire).map_err(|_| CallError::Result(-1))?;
    call(
        fd,
        KSU_KPM_CONTROL,
        name.as_ptr() as u64,
        wire.as_ptr() as u64,
    )
}

fn control(fd: i32, wire: &str) -> Result<(i32, Vec<u8>)> {
    match control_out(fd, wire) {
        Ok(output) => Ok((output.len() as i32, output)),
        Err(CallError::Ioctl(io_error)) if unsupported_ioctl(io_error.raw_os_error()) => {
            let result = match control_legacy(fd, wire) {
                Ok(result) => result,
                Err(failure) => {
                    return Err(error_text(KSU_KPM_CONTROL, failure));
                }
            };
            Ok((result, Vec::new()))
        }
        Err(CallError::Result(result)) if unsupported_ioctl(error_code(result)) => {
            let result = match control_legacy(fd, wire) {
                Ok(result) => result,
                Err(failure) => {
                    return Err(error_text(KSU_KPM_CONTROL, failure));
                }
            };
            Ok((result, Vec::new()))
        }
        Err(failure) => {
            return Err(error_text(KSU_KPM_CONTROL_OUT, failure));
        }
    }
}

fn error_code(result: i32) -> Option<i32> {
    (result < 0).then_some(-result)
}

fn unsupported_ioctl(code: Option<i32>) -> bool {
    matches!(code, Some(libc::ENOTTY | libc::EOPNOTSUPP | libc::EINVAL))
}

pub(crate) fn ctl0_config(fd: &Arc<OwnedFd>, wire: &str) -> Result<()> {
    let (result, _) = control(fd.as_raw_fd(), wire)?;
    if result == 0 {
        Ok(())
    } else {
        Err(format!("KSU kpm ctl0 config failed: {result}").into())
    }
}

pub(crate) fn ctl0_read_raw(fd: &Arc<OwnedFd>, wire: &str) -> Result<String> {
    let (result, output) = control(fd.as_raw_fd(), wire)?;
    if result <= 0 || output.is_empty() {
        return Err("KSU kpm ctl0 returned an empty reply".into());
    }
    let length = (result as usize).min(output.len());
    Ok(String::from_utf8_lossy(&output[..length]).into_owned())
}

pub(crate) fn load(fd: &Arc<OwnedFd>, artifact: &Path, filesystem_hiding: bool) -> Result<()> {
    use std::os::unix::ffi::OsStrExt;

    let path = CString::new(artifact.as_os_str().as_bytes())?;
    let arg2 = if filesystem_hiding {
        load_args(true).as_ptr() as u64
    } else {
        0
    };
    match call(fd.as_raw_fd(), KSU_KPM_LOAD, path.as_ptr() as u64, arg2) {
        Ok(_) => Ok(()),
        Err(failure) => {
            return Err(error_text(KSU_KPM_LOAD, failure));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ctext_rejects_output_without_a_terminator() {
        assert_eq!(ctext(b"vpnhide\0").unwrap(), b"vpnhide");
        assert!(ctext(b"vpnhide").is_err());
    }

    #[test]
    fn result_errors_keep_the_operation_number() {
        let message = error_text(11, CallError::Result(-2)).to_string();
        assert!(message.contains("11"));
        assert!(message.contains("-2"));
    }

    #[test]
    fn fallback_is_limited_to_unsupported_operations() {
        assert!(unsupported_ioctl(Some(libc::ENOTTY)));
        assert!(unsupported_ioctl(Some(libc::EOPNOTSUPP)));
        assert!(unsupported_ioctl(Some(libc::EINVAL)));
        assert!(!unsupported_ioctl(Some(libc::EPERM)));
        assert!(!unsupported_ioctl(Some(libc::EACCES)));
        assert_eq!(error_code(-95), Some(95));
        assert_eq!(error_code(0), None);
    }
}
