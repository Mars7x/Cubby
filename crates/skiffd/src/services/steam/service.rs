//! Steam as one of the daemon's game services: what the window shows of it,
//! its account, and how its games start beside Steam's client.

use super::appid;
use crate::Service;
use crate::services::{GameService, ShopSite, Social};
use skiff_core::{GameId, Source};
use skiff_proto::{
    Error, ErrorKind, Features, Response, ServiceInfo, Shop, ShopAction, SignInWay, SignInWith,
    Status,
};

/// Steam.
pub(crate) struct Steam;

/// The store's front page.
const STORE: &str = "https://store.steampowered.com/";

/// The scheme Steam's pages ask its client by: `steam://install/620`.
const LAUNCHER_SCHEME: &str = "steam:";

impl GameService for Steam {
    fn source(&self) -> Source {
        Source::Steam
    }

    fn start(&self, service: std::sync::Arc<Service>) {
        service.use_chosen_steam_folder();
        super::start_sync(service);
    }

    fn refresh(&self, service: &Service) {
        service.request_steam_sync();
    }

    fn check_updates(&self, service: &Service) -> Result<(), Error> {
        match service.steam_session()? {
            Some(session) => service.check_steam_updates(&session),
            None => Ok(()),
        }
    }

    fn info(&self) -> ServiceInfo {
        ServiceInfo {
            source: Source::Steam,
            name: "Steam".into(),
            badge: "STEAM".into(),
            icon: "steam".into(),
            features: Features {
                install: true,
                verify: true,
                uninstall: true,
                friends: true,
                chat: true,
                achievements: true,
                cloud_saves: true,
                add_ons: true,
            },
            shop: Some(Shop {
                name: "Steam Store".into(),
                home: STORE.into(),
                hosts: vec!["steampowered.com".into(), "steamcommunity.com".into()],
                launcher_scheme: Some(LAUNCHER_SCHEME.into()),
                // Steam's own header (Skiff's is there) and footer.
                hidden: vec!["#global_header".into(), "#footer".into()],
                handed_off: None,
                product_path: Some("/app/".into()),
                // Steam's store's own background.
                // Its menu bar's, which meets the window's header; the
                // sidebar a lighter blue (EF), so it
                // stands apart from the page and its art.
                page_colour: 0x182534,
                sidebar_colour: Some(0x223246),
                // Its session is an access token, good for about a day.
                sign_in_hours: Some(12),
                sign_in_answer: None,
                sign_in_hosts: Vec::new(),
            }),
            sign_in: SignInWay::PasswordOrQr,
            add_friend_by: "Friend code".into(),
        }
    }

    fn account(&self, service: &Service) -> skiff_proto::AccountState {
        let account = service.steam_account();
        skiff_proto::AccountState {
            client: service.hidden_steam_account(account.as_ref()),
            account,
            signed_out: service.steam().signed_out.clone(),
        }
    }

    fn sign_in_client(&self, service: &Service) -> Result<Response, Error> {
        service.sign_in_hidden_steam()
    }

    fn sign_in_url(&self, _service: &Service) -> Result<Response, Error> {
        Err(signs_in_in_the_window())
    }

    fn sign_in(&self, _service: &Service, _code: &str) -> Result<Response, Error> {
        Err(signs_in_in_the_window())
    }

    fn sign_out(&self, service: &Service) -> Result<Response, Error> {
        service.steam_sign_out()?;
        Ok(Response::Done)
    }

    fn begin_sign_in(&self, service: &Service, with: SignInWith) -> Result<Response, Error> {
        service.begin_steam_sign_in(with)
    }

    fn sign_in_code(&self, service: &Service, code: &str) -> Result<Response, Error> {
        service.steam_sign_in_code(code)
    }

    fn cancel_sign_in(&self, service: &Service) -> Result<Response, Error> {
        service.cancel_steam_sign_in();
        Ok(Response::Done)
    }

    fn installs(&self) -> Option<&dyn crate::services::Installs> {
        Some(self)
    }

    fn wishlist(&self, service: &Service) -> Result<Response, Error> {
        service.steam_wishlist()
    }

    fn compatibility(&self, service: &Service, game: &GameId) -> Result<Response, Error> {
        service.steam_compatibility(game)
    }

    fn branches(&self, service: &Service, game: &GameId) -> Result<Response, Error> {
        service.steam_branches(game)
    }

    fn choose_branch(
        &self,
        service: &Service,
        game: &GameId,
        branch: &str,
    ) -> Result<Response, Error> {
        service.steam_choose_branch(game, branch)
    }

    fn choose_language(
        &self,
        service: &Service,
        game: &GameId,
        language: &str,
    ) -> Result<Response, Error> {
        service.steam_choose_language(game, language)
    }

    fn unlock_branches(
        &self,
        service: &Service,
        game: &GameId,
        code: &str,
    ) -> Result<Response, Error> {
        service.steam_unlock_branches(game, code)
    }

    fn achievements(
        &self,
        service: &Service,
        game: &GameId,
        pictures: crate::kept::Pictures,
    ) -> Result<Response, Error> {
        service.steam_achievements(game, pictures)
    }

    fn social(&self) -> Option<&dyn Social> {
        Some(self)
    }

    fn shop(&self) -> Option<&dyn ShopSite> {
        Some(self)
    }

    fn cloud_saves(&self) -> Option<&dyn crate::services::CloudSaves> {
        Some(self)
    }

    fn preferences_changed(&self, service: &Service) {
        service.use_chosen_steam_folder();
        service.steam_preferences_changed();
    }

    fn check_launch(&self, service: &Service, game: &GameId) -> Result<(), Error> {
        if !service.steam_installed_here(game) {
            // Installed by the user's own Steam client: Steam's own launch
            // details for it, and its files stay where they are.
            return service.prepare_external_steam_launch(game);
        }
        // A pre-load: its files are here before it's out.
        if let Some(out) = service.steam_not_out_yet(game) {
            return Err(Error::new(ErrorKind::WrongState, out));
        }
        Ok(())
    }

    // Every Steam game runs beside the hidden client, which tells Steam
    // it's being played and counts its playtime.
    fn game_exited(&self, service: &Service, game: &GameId) {
        service.hidden_steam_game_exited(game);
    }

    fn install_scripts(
        &self,
        service: &Service,
        game: &GameId,
        folder: &std::path::Path,
    ) -> Result<Vec<crate::services::ScriptRun>, Error> {
        service.steam_install_scripts(game, folder)
    }

    fn umu_id(&self, game: &GameId) -> Option<String> {
        appid(game).ok().map(|appid| format!("umu-{appid}"))
    }

    fn launch_prefix(&self, service: &Service, game: &GameId) -> Option<std::path::PathBuf> {
        service.external_steam_launch(game)?.prefix
    }

    fn launch_proton(&self, service: &Service, game: &GameId) -> Option<std::path::PathBuf> {
        service.external_steam_launch(game)?.proton
    }

    fn beside_client(&self, service: &Service, game: &GameId) -> Option<bool> {
        service
            .runs_beside_hidden_steam(game)
            .then(|| !super::client::ready())
    }

    fn client_tools_due(&self, service: &Service, game: &GameId) -> bool {
        service.client_runtimes(game).iter().any(|(_, due)| *due)
    }

    fn client_tools(
        &self,
        service: &Service,
        game: &GameId,
        report: &mut dyn FnMut(skiff_proto::StartStep),
        notes: &mut Vec<String>,
    ) -> Vec<(String, String)> {
        let mut environment = Vec::new();
        for (runtime, due) in service.client_runtimes(game) {
            if due {
                report(skiff_proto::StartStep::AntiCheat);
            }
            // Online play won't work without it; the game still starts.
            match service.anti_cheat_runtime(runtime) {
                Ok(variable) => environment.push(variable),
                Err(err) => notes.push(format!("anti-cheat runtime: {err}")),
            }
        }
        environment
    }

    fn ready_client(
        &self,
        service: &Service,
        game: &GameId,
        report: &mut dyn FnMut(skiff_proto::StartStep),
    ) -> Result<Option<std::path::PathBuf>, Error> {
        // What Skiff installed runs beside the hidden client, where there is
        // one (Skiff's Flatpak).
        if !service.runs_beside_hidden_steam(game) {
            return Ok(None);
        }
        service.ready_hidden_steam(game, report).map(Some)
    }

    fn launch_template(&self, service: &Service, game: &GameId) -> Option<String> {
        service.external_steam_launch(game)?.options
    }

    fn umu_store(&self) -> &'static str {
        "steam"
    }

    fn launch_arguments(
        &self,
        service: &Service,
        game: &GameId,
        _windows: bool,
    ) -> (Vec<String>, Vec<String>) {
        let arguments = if service.steam_installed_here(game) {
            service.steam_arguments(game)
        } else {
            service
                .external_steam_launch(game)
                .map(|external| external.launch.arguments)
                .unwrap_or_default()
        };
        let installed = service
            .library()
            .get(game)
            .and_then(|entry| entry.game.install.installation().map(|i| i.path.clone()));
        let notes = installed
            .and_then(|folder| service.tell_game_its_workshop(game, &folder))
            .into_iter()
            .collect();
        (words(&arguments), notes)
    }
}

impl Service {
    pub(super) fn external_steam_launch(&self, game: &GameId) -> Option<super::ExternalLaunch> {
        crate::util::lock(&self.services.steam.external_launches)
            .get(game)
            .cloned()
    }

    fn prepare_external_steam_launch(&self, game: &GameId) -> Result<(), Error> {
        let (folder, platform) = self
            .library()
            .get(game)
            .and_then(|entry| entry.game.install.installation().cloned())
            .map(|install| (install.path, install.platform))
            .ok_or_else(|| Error::new(ErrorKind::WrongState, "it isn't installed"))?;
        let (session, info) = self.steam_info(game)?;
        let content = self.steam_content(&session, &info)?;
        let system = if platform == skiff_core::Platform::Windows {
            "windows"
        } else {
            "linux"
        };
        let launches = content.launches_for(system);
        let (launch, executable) =
            installed_external_launch(&folder, &launches).ok_or_else(|| {
                Error::new(
                    ErrorKind::Store,
                    format!("Steam lists no installed {system} program for this game"),
                )
            })?;
        let prefix = (platform == skiff_core::Platform::Windows)
            .then(|| external_prefix(&folder, game.key()))
            .flatten();
        let local = skiff_steam::local::find();
        let proton = (platform == skiff_core::Platform::Windows)
            .then(|| {
                let local = local.as_ref()?;
                // Steam's own list of its tools, to find the one it chose by
                // app; without it, the tool is guessed by name.
                let tools =
                    skiff_steam::pics::app_info(&session, &[skiff_steam::local::COMPAT_TOOLS_APP])
                        .ok()
                        .and_then(|infos| infos.into_iter().next())
                        .map(|tools| tools.info);
                local.compatibility_tool(appid(game).ok()?, tools.as_ref())
            })
            .flatten();
        let options = local
            .as_ref()
            .and_then(|local| local.launch_options(appid(game).ok()?));
        if prefix.is_some() && proton.is_none() {
            return Err(Error::new(
                ErrorKind::Store,
                "Steam's selected Proton build isn't installed; refusing to alter its existing prefix",
            ));
        }
        crate::util::lock(&self.services.steam.external_launches).insert(
            game.clone(),
            super::ExternalLaunch {
                launch,
                prefix,
                proton,
                options,
            },
        );
        self.edit_library(|entries| {
            entries.get_mut(game).map(|entry| {
                entry.executable = Some(executable);
                entry.game.clone()
            })
        })?;
        Ok(())
    }
}

fn installed_external_launch(
    folder: &std::path::Path,
    launches: &[&skiff_steam::content::Launch],
) -> Option<(skiff_steam::content::Launch, std::path::PathBuf)> {
    let folder_real = folder.canonicalize().ok()?;
    launches.iter().find_map(|launch| {
        let relative = std::path::PathBuf::from(launch.executable.replace('\\', "/"));
        if relative.is_absolute()
            || relative.components().any(|part| {
                matches!(
                    part,
                    std::path::Component::ParentDir
                        | std::path::Component::RootDir
                        | std::path::Component::Prefix(_)
                )
            })
        {
            return None;
        }
        let executable = folder.join(relative);
        let real = executable.canonicalize().ok()?;
        (real.starts_with(&folder_real) && real.is_file()).then(|| ((*launch).clone(), executable))
    })
}

fn external_prefix(folder: &std::path::Path, appid: &str) -> Option<std::path::PathBuf> {
    let common = folder.parent()?;
    if common.file_name()? != "common" {
        return None;
    }
    let prefix = common.parent()?.join("compatdata").join(appid);
    prefix.is_dir().then_some(prefix)
}

impl ShopSite for Steam {
    fn web_sign_in(&self, service: &Service) -> Result<Response, Error> {
        service.steam_web_sign_in()
    }

    fn shop_link(&self, url: &str) -> Option<ShopAction> {
        let (appid, play) = launcher_request(url)?;
        Some(ShopAction {
            game: crate::services::steam::steam_id(appid)?,
            play,
        })
    }
}

/// What a `steam://` link asks: the app, and whether to play it (else
/// install it). `steam://install/620`, `steam://run/620`,
/// `steam://rungameid/620`.
fn launcher_request(url: &str) -> Option<(u32, bool)> {
    let rest = url.strip_prefix(LAUNCHER_SCHEME)?.trim_start_matches('/');
    let (action, rest) = rest.split_once('/')?;
    let appid: u32 = rest.split(['/', '?']).next()?.parse().ok()?;
    match action {
        "install" => Some((appid, false)),
        "run" | "rungameid" | "launch" => Some((appid, true)),
        _ => None,
    }
}

impl Social for Steam {
    fn friends(&self, service: &Service) -> Result<Response, Error> {
        Ok(service.steam_friends())
    }

    fn profile(&self, service: &Service, account: &str) -> Result<Response, Error> {
        service.steam_profile(account)
    }

    fn own_status(&self, service: &Service) -> Response {
        Response::OwnStatus(service.steam_own_status_now())
    }

    fn set_status(&self, service: &Service, status: Status) -> Result<Response, Error> {
        service.steam_set_status(status)
    }

    fn compare_achievements(
        &self,
        service: &Service,
        account: &str,
        achievement_set: &str,
        pictures: crate::kept::Pictures,
    ) -> Result<Response, Error> {
        service.steam_compare_achievements(account, achievement_set, pictures)
    }

    fn befriend(&self, service: &Service, account: &str) -> Result<Response, Error> {
        service.steam_befriend(account)
    }

    fn unfriend(&self, service: &Service, account: &str) -> Result<Response, Error> {
        service.steam_unfriend(account)
    }

    fn add_friend(&self, service: &Service, name: &str) -> Result<Response, Error> {
        service.steam_befriend(name)
    }

    fn conversations(&self, service: &Service) -> Result<Response, Error> {
        service.steam_conversations()
    }

    fn set_nickname(
        &self,
        service: &Service,
        account: &str,
        nickname: &str,
    ) -> Result<Response, Error> {
        service.steam_set_nickname(account, nickname)
    }

    fn set_blocked(
        &self,
        service: &Service,
        account: &str,
        block: bool,
    ) -> Result<Response, Error> {
        service.steam_set_blocked(account, block)
    }

    fn join(&self, service: &Service, account: &str) -> Result<Response, Error> {
        service.steam_join(account)
    }

    fn leave_chat(&self, service: &Service, chat: &skiff_proto::Chat) -> Result<Response, Error> {
        service.steam_leave_chat(chat)
    }

    fn messages(&self, service: &Service, chat: &skiff_proto::Chat) -> Result<Response, Error> {
        service.steam_messages(chat)
    }

    fn send_message(
        &self,
        service: &Service,
        chat: &skiff_proto::Chat,
        text: &str,
    ) -> Result<Response, Error> {
        service.steam_send_message(chat, text)
    }
}

/// A launch option's arguments as words: split at spaces, except inside
/// double quotes.
pub(super) fn words(arguments: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    for c in arguments.chars() {
        match c {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
            }
            c => word.push(c),
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

fn signs_in_in_the_window() -> Error {
    Error::new(
        ErrorKind::Unsupported,
        "Steam signs in with a password or a QR code, in the window",
    )
}

#[cfg(test)]
mod tests {
    use skiff_steam::content::Launch;

    #[test]
    fn steam_links_name_the_game_and_what_to_do() {
        assert_eq!(
            super::launcher_request("steam://install/620"),
            Some((620, false))
        );
        assert_eq!(
            super::launcher_request("steam://run/620/"),
            Some((620, true))
        );
        assert_eq!(
            super::launcher_request("steam://rungameid/1030300"),
            Some((1030300, true))
        );
        assert_eq!(super::launcher_request("steam://store/620"), None);
        assert_eq!(
            super::launcher_request("https://store.steampowered.com/"),
            None
        );
    }

    #[test]
    fn arguments_split_at_spaces_outside_quotes() {
        assert_eq!(
            super::words(r#"-dx12  -profile "My Name" +x"#),
            ["-dx12", "-profile", "My Name", "+x"]
        );
        assert!(super::words("").is_empty());
    }

    #[test]
    fn an_external_launch_stays_in_its_install_and_keeps_its_prefix() {
        let root = tempfile::tempdir().unwrap();
        let steamapps = root.path().join("steamapps");
        let folder = steamapps.join("common/Orchard");
        std::fs::create_dir_all(folder.join("bin")).unwrap();
        std::fs::create_dir_all(steamapps.join("compatdata/123")).unwrap();
        std::fs::write(folder.join("bin/Orchard.exe"), b"MZ").unwrap();
        let good = Launch {
            executable: r"bin\Orchard.exe".into(),
            arguments: "-dx12".into(),
            ..Launch::default()
        };
        let escape = Launch {
            executable: "../outside.exe".into(),
            ..Launch::default()
        };
        let (found, path) = super::installed_external_launch(&folder, &[&escape, &good]).unwrap();
        assert_eq!(found.arguments, "-dx12");
        assert_eq!(path, folder.join("bin/Orchard.exe"));
        assert_eq!(
            super::external_prefix(&folder, "123"),
            Some(steamapps.join("compatdata/123"))
        );
    }
}
