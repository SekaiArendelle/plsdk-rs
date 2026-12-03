//! Public user profile returned by authentication and profile refresh.

/// Authenticated account details used by the API client.
///
/// The credential fields intentionally have no `Debug` implementation so they are not
/// accidentally included in diagnostic output.
pub struct User {
    pub id: String,
    pub nickname: String,
    pub signature: Option<String>,
    pub gold: i64,
    pub level: i64,
    pub avatar: i64,
    pub avatar_region: i64,
    pub decoration: i64,
    pub verification: Option<String>,
    pub token: String,
    pub auth_code: String,
    pub domain: String,
}

impl User {
    /// Return the account identifier.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Return the profile nickname.
    pub fn nickname(&self) -> &str {
        &self.nickname
    }
}
