use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::thread;

use serde::{Deserialize, Serialize};
use zbus::interface;

/// Represents a StatusNotifierItem background application icon/service on D-Bus.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrayItem {
    pub service_id: String,
    pub bus_name: String,
    pub object_path: String,
    pub title: String,
    pub icon_name: Option<String>,
}

#[derive(Clone, Default)]
struct WatcherRegistry {
    services: Arc<Mutex<HashSet<String>>>,
}

struct StatusNotifierWatcherIface {
    registry: WatcherRegistry,
}

#[interface(name = "org.kde.StatusNotifierWatcher")]
impl StatusNotifierWatcherIface {
    fn register_status_notifier_item(
        &mut self,
        service: &str,
        #[zbus(header)] header: zbus::message::Header<'_>,
    ) {
        let sender = header
            .sender()
            .map(|s| s.as_str().to_string())
            .unwrap_or_default();
        let entry = if service.starts_with('/') {
            format!("{sender}{service}")
        } else if service.contains('/') {
            service.to_string()
        } else {
            format!("{service}/StatusNotifierItem")
        };
        if let Ok(mut guard) = self.registry.services.lock() {
            guard.insert(entry);
        }
    }

    fn register_status_notifier_host(&mut self, _service: &str) {}

    #[zbus(property)]
    fn registered_status_notifier_items(&self) -> Vec<String> {
        self.registry
            .services
            .lock()
            .map(|g| g.iter().cloned().collect())
            .unwrap_or_default()
    }

    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn protocol_version(&self) -> i32 {
        0
    }
}

pub struct SniTrayHost {
    registry: WatcherRegistry,
}

impl SniTrayHost {
    /// Spawns a lightweight StatusNotifierWatcher D-Bus host thread (or attaches to an existing one).
    pub fn spawn() -> Self {
        let registry = WatcherRegistry::default();
        let reg_clone = registry.clone();

        thread::Builder::new()
            .name("nagi-sni-tray".into())
            .spawn(move || {
                let Ok(conn) = zbus::blocking::Connection::session() else {
                    return;
                };
                let _ = conn
                    .object_server()
                    .at(
                        "/StatusNotifierWatcher",
                        StatusNotifierWatcherIface {
                            registry: reg_clone.clone(),
                        },
                    );
                let _ = conn.request_name("org.kde.StatusNotifierWatcher");
                // Keep connection alive passively on D-Bus socket without polling
                loop {
                    thread::park();
                }
            })
            .ok();

        Self { registry }
    }

    /// Queries currently active StatusNotifierItems (both locally registered & existing session watcher).
    pub fn items(&self) -> Vec<TrayItem> {
        let Ok(conn) = zbus::blocking::Connection::session() else {
            return Vec::new();
        };

        let mut raw_ids: Vec<String> = self
            .registry
            .services
            .lock()
            .map(|g| g.iter().cloned().collect())
            .unwrap_or_default();

        // Also check if another session watcher already holds items (e.g. nested mode)
        if let Ok(reply) = conn.call_method(
            Some("org.kde.StatusNotifierWatcher"),
            "/StatusNotifierWatcher",
            Some("org.freedesktop.DBus.Properties"),
            "Get",
            &("org.kde.StatusNotifierWatcher", "RegisteredStatusNotifierItems"),
        ) && let Ok(val) = reply.body().deserialize::<zbus::zvariant::OwnedValue>()
            && let Ok(vec) = Vec::<String>::try_from(val)
        {
            for id in vec {
                if !raw_ids.contains(&id) {
                    raw_ids.push(id);
                }
            }
        }

        let mut alive = Vec::new();
        let mut dead = Vec::new();

        for id in raw_ids {
            let (bus_name, object_path) = split_sni_id(&id);
            match fetch_sni_item(&conn, &id, &bus_name, &object_path) {
                Some(item) => alive.push(item),
                None => dead.push(id),
            }
        }

        if !dead.is_empty()
            && let Ok(mut guard) = self.registry.services.lock()
        {
            for d in dead {
                guard.remove(&d);
            }
        }

        alive.sort_by(|a, b| a.title.cmp(&b.title));
        alive
    }

    pub fn activate_item(&self, item: &TrayItem, x: i32, y: i32) {
        let Ok(conn) = zbus::blocking::Connection::session() else {
            return;
        };
        let ok = conn
            .call_method(
                Some(item.bus_name.as_str()),
                item.object_path.as_str(),
                Some("org.kde.StatusNotifierItem"),
                "Activate",
                &(x, y),
            )
            .is_ok();
        if !ok {
            let _ = conn.call_method(
                Some(item.bus_name.as_str()),
                item.object_path.as_str(),
                Some("org.kde.StatusNotifierItem"),
                "ContextMenu",
                &(x, y),
            );
        }
    }
}

fn split_sni_id(id: &str) -> (String, String) {
    if let Some(idx) = id.find('/') {
        (id[..idx].to_string(), id[idx..].to_string())
    } else {
        (id.to_string(), "/StatusNotifierItem".to_string())
    }
}

fn fetch_sni_item(
    conn: &zbus::blocking::Connection,
    service_id: &str,
    bus: &str,
    path: &str,
) -> Option<TrayItem> {
    let title = get_str_prop(conn, bus, path, "Title")
        .filter(|s| !s.is_empty())
        .or_else(|| get_str_prop(conn, bus, path, "Id"))?;
    let icon_name = get_str_prop(conn, bus, path, "IconName").filter(|s| !s.is_empty());
    Some(TrayItem {
        service_id: service_id.to_string(),
        bus_name: bus.to_string(),
        object_path: path.to_string(),
        title,
        icon_name,
    })
}

fn get_str_prop(
    conn: &zbus::blocking::Connection,
    bus: &str,
    path: &str,
    prop: &str,
) -> Option<String> {
    let reply = conn
        .call_method(
            Some(bus),
            path,
            Some("org.freedesktop.DBus.Properties"),
            "Get",
            &("org.kde.StatusNotifierItem", prop),
        )
        .ok()?;
    let val: zbus::zvariant::OwnedValue = reply.body().deserialize().ok()?;
    String::try_from(val).ok()
}
