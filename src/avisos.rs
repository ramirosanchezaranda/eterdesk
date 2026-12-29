//! Notificaciones de Windows. Se leen con el permiso del usuario y no salen de la PC.
use windows::UI::Notifications::{KnownNotificationBindings, Management::{UserNotificationListener, UserNotificationListenerAccessStatus as Acceso}, NotificationKinds};

#[derive(Clone, Debug, PartialEq, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Aviso {
    pub id: u32,
    pub app: String,
    /// para abrirla y para su ícono
    pub aumid: String,
    pub titulo: String,
    pub texto: String,
    /// 100 ns desde 1601, hora universal
    pub cuando: i64,
}

/// Err = Windows no dio permiso o no lo permite a esta app. No llamar desde el hilo de la interfaz.
pub fn leer(pedir: bool) -> Result<Vec<Aviso>, String> {
    #[cfg(feature = "demo")]
    if let Ok(b) = std::fs::read("C:\\avisos.json") { return serde_json::from_slice(&b).map_err(|e| e.to_string()) }
    let f = || -> windows::core::Result<Option<Vec<Aviso>>> {
        let l = UserNotificationListener::Current()?;
        let mut a = l.GetAccessStatus()?;
        if a != Acceso::Allowed && pedir { a = l.RequestAccessAsync()?.get()? }
        if a != Acceso::Allowed { return Ok(None) }
        let mut v = vec![];
        for n in l.GetNotificationsAsync(NotificationKinds::Toast)?.get()? {
            // una notificación rara no tiene que tapar a las demás
            let one = || -> windows::core::Result<Aviso> {
                let mut t: Vec<String> = vec![];
                for e in n.Notification()?.Visual()?.GetBinding(&KnownNotificationBindings::ToastGeneric()?)?.GetTextElements()? { t.push(e.Text()?.to_string()) }
                let info = n.AppInfo();
                Ok(Aviso {
                    id: n.Id()?, cuando: n.CreationTime()?.UniversalTime,
                    app: info.as_ref().ok().and_then(|i| i.DisplayInfo().ok()?.DisplayName().ok()).map(|s| s.to_string()).unwrap_or_else(|| "Windows".into()),
                    aumid: info.as_ref().ok().and_then(|i| i.AppUserModelId().ok()).map(|s| s.to_string()).unwrap_or_default(),
                    titulo: t.first().cloned().unwrap_or_default(), texto: t.get(1..).unwrap_or_default().join("\n"),
                })
            };
            if let Ok(a) = one() { v.push(a) }
        }
        v.sort_by_key(|a| std::cmp::Reverse(a.cuando));
        Ok(Some(v))
    };
    match f() { Ok(Some(v)) => Ok(v), Ok(None) => Err("permiso".into()), Err(e) => Err(e.message()) }
}

pub fn quitar(id: Option<u32>) {
    if let Ok(l) = UserNotificationListener::Current() { let _ = match id { Some(i) => l.RemoveNotification(i), None => l.ClearNotifications() }; }
}
