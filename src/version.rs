//! Single source of truth for the application version
//! (docs/PLAN.md, versioning).

/// The application version: `major.minor.build`.
///
/// - `major` and `minor` change only when the user instructs it.
/// - `build` increments by one every time the project is built, as part
///   of the same commit, so HEAD always matches the shipped binary's
///   version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub build: u32,
}

impl Version {
    pub const CURRENT: Version = Version {
        major: 0,
        minor: 1,
        build: 24,
    };

    pub fn as_string(self) -> String {
        format!("{}.{}.{}", self.major, self.minor, self.build)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cargo_manifest_version_stays_in_sync() {
        let manifest = include_str!("../Cargo.toml");
        let version = crate::update::parse_package_version(manifest)
            .expect("Cargo.toml must declare a version in [package]");
        assert_eq!(version.0, Version::CURRENT.major);
        assert_eq!(version.1, Version::CURRENT.minor);
        assert_eq!(version.2, Version::CURRENT.build);
    }
}
