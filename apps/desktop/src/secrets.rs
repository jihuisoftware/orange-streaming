pub use orange_credentials::transform;
use windows::Win32::System::Com::CoCreateGuid;
use windows::core::Result;

pub fn token() -> Result<String> {
    // Both the management credential and the encoder key have separate random values.
    Ok(format!("{:032x}", unsafe { CoCreateGuid()? }.to_u128()))
}
