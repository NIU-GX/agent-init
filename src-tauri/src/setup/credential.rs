use super::Result;
use zeroize::Zeroizing;
// 已保存的待验证 Key 与普通客户端当前生效的凭据使用不同条目。
pub(crate) struct ActiveKey {
    entry: keyring::Entry,
    previous: Option<Zeroizing<String>>,
    installed: Zeroizing<String>,
}
impl ActiveKey {
    pub(crate) fn bind(platform: &str, key: &str) -> Result<Option<Self>> {
        if cfg!(test) {
            return Ok(None);
        }
        let entry = crate::setup::client_key_entry(platform)?;
        let previous = match entry.get_password() {
            Ok(v) => Some(Zeroizing::new(v)),
            Err(keyring::Error::NoEntry) => None,
            Err(_) => return Err("storage"),
        };
        if previous.as_ref().is_some_and(|v| v.as_str() == key) {
            return Ok(None);
        }
        entry.set_password(key).map_err(|_| "storage")?;
        Ok(Some(Self {
            entry,
            previous,
            installed: Zeroizing::new(key.to_owned()),
        }))
    }
    pub(crate) fn commit(&mut self) {
        self.installed.clear();
    }
}
impl Drop for ActiveKey {
    fn drop(&mut self) {
        if !self.installed.is_empty()
            && self
                .entry
                .get_password()
                .ok()
                .map(Zeroizing::new)
                .as_deref()
                == Some(&*self.installed)
        {
            if let Some(previous) = &self.previous {
                let _ = self.entry.set_password(previous);
            } else {
                let _ = self.entry.delete_credential();
            }
        }
    }
}
