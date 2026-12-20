//! Password change calls shared by every target. The desktop's `commit_own_password` also forgets the saved sign-in,
//! so it stays with the sign-in store (native); the browser keeps its token in memory and has its own in `web.rs`.
use crate::{Client, RequestError};
use serde::{Serialize, de::DeserializeOwned};

#[derive(Serialize)]
struct AdministrationPassword<'a, T> { request: &'a T, password: &'a str }

#[derive(Serialize)]
struct OwnPassword<'a> { current_password: &'a str, password: &'a str }

#[cfg_attr(not(target_arch = "wasm32"), maybe_async::must_be_sync)]
#[cfg_attr(target_arch = "wasm32", maybe_async::must_be_async)]
impl Client {
    pub async fn preview_account_password<T: DeserializeOwned>(
        &self, request: &impl Serialize, password: &str,
) -> Result<T, RequestError> {
        self.admin_post("/api/v1/admin/accounts/password-preview", &AdministrationPassword { request, password }).await
    }

    pub async fn preview_own_password<T: DeserializeOwned>(&self, current_password: &str, password: &str) -> Result<T, RequestError> {
        self.account_post("/api/v1/me/password-preview", &OwnPassword { current_password, password }).await
    }
}
