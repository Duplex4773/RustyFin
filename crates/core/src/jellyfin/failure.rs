//! Errors that clients can categorize without inspecting response messages or URLs.
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountFailure {
    SignInRequired,
    SignInDeclined,
    WrongProfile,
    Redirected,
    PairingExpired,
}

impl fmt::Display for AccountFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::SignInRequired => "Sign in first.",
            Self::SignInDeclined => "Jellyfin declined sign-in. Check your username and password or contact your server administrator.",
            Self::WrongProfile => "This title belongs to another Jellyfin profile.",
            Self::Redirected => "Sign-in was redirected. Enter the final Jellyfin server address.",
            Self::PairingExpired => "The pairing code expired. Request a new code.",
        })
    }
}

impl std::error::Error for AccountFailure {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureKind {
    Account(AccountFailure),
    Connection,
    Timeout,
    Unauthorized,
    Forbidden,
    Missing,
    Server,
    InvalidResponse,
    Other,
}

impl FailureKind {
    fn unreachable(self) -> bool {
        matches!(self, Self::Connection | Self::Timeout | Self::Server)
    }
}

pub fn classify(error: &anyhow::Error) -> FailureKind {
    if let Some(account) = error.downcast_ref::<AccountFailure>() {
        return FailureKind::Account(*account);
    }
    let Some(http) = error.downcast_ref::<reqwest::Error>() else {
        return FailureKind::Other;
    };
    match http.status().map(|status| status.as_u16()) {
        Some(401) => FailureKind::Unauthorized,
        Some(403) => FailureKind::Forbidden,
        Some(404) => FailureKind::Missing,
        Some(500..=599) => FailureKind::Server,
        _ if http.is_timeout() => FailureKind::Timeout,
        _ if http.is_connect() => FailureKind::Connection,
        _ if http.is_decode() => FailureKind::InvalidResponse,
        // The connection can close after the request starts, before any HTTP status arrives.
        None if http.is_request() => FailureKind::Connection,
        _ => FailureKind::Other,
    }
}

/// A completed library probe for the authenticated address. A rejected login
/// requires fresh credentials while an unreachable server can use cached data.
pub enum LibraryProbe {
    Online(Vec<super::Item>),
    Offline,
    SignInRequired,
    Failed(FailureKind),
}

/// An outage that can be recovered by using account-scoped cached content.
pub fn unreachable(error: &anyhow::Error) -> bool {
    classify(error).unreachable()
}

impl super::Server {
    pub fn probe_libraries(&self, timeout: std::time::Duration) -> LibraryProbe {
        match self.libraries_with_timeout(timeout) {
            Ok(libraries) => LibraryProbe::Online(libraries),
            Err(error) => match classify(&error) {
                FailureKind::Unauthorized => LibraryProbe::SignInRequired,
                kind if kind.unreachable() => LibraryProbe::Offline,
                kind => LibraryProbe::Failed(kind),
            },
        }
    }
}
