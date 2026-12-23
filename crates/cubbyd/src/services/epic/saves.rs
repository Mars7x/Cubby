//! Epic's side of cloud saves (decision 0012): the save folder from the
//! catalogue, the account's saves in Epic's cloud, and packing and sending
//! a save up as Epic's launcher does.

use super::service::Epic;
use crate::Service;
use crate::services::{CloudSave, CloudSaves};
use cubby_core::{GameId, SaveFile, SaveRules};

impl CloudSaves for Epic {
    fn rules(&self, service: &Service, game: &GameId) -> Result<Option<SaveRules>, String> {
        service.catalog_saves(game)
    }

    fn account_variable(&self, service: &Service) -> Result<Option<(String, String)>, String> {
        let session = service
            .fresh_session()
            .map_err(|err| err.message)?
            .ok_or("sign in to Epic to sync saves")?;
        Ok(Some(("{epicid}".to_owned(), session.account_id)))
    }

    fn saves(&self, service: &Service, game: &GameId) -> Result<Vec<CloudSave>, String> {
        Ok(cloud_files(service, game)?
            .1
            .saves()
            .into_iter()
            .map(|save| CloudSave {
                name: save.name,
                made: save.made,
            })
            .collect())
    }

    fn download(
        &self,
        service: &Service,
        game: &GameId,
        save: &CloudSave,
    ) -> Result<Vec<SaveFile>, String> {
        let (_, files) = cloud_files(service, game)?;
        let found = files
            .saves()
            .into_iter()
            .find(|listed| listed.name == save.name)
            .ok_or_else(|| format!("{} is no longer in Epic's cloud", save.name))?;
        service
            .epic_client()
            .download_save(&files, &found)
            .map_err(|err| err.to_string())
    }

    fn upload(
        &self,
        service: &Service,
        game: &GameId,
        rules: &SaveRules,
        files: &[SaveFile],
        made: u64,
    ) -> Result<String, String> {
        let session = service
            .fresh_session()
            .map_err(|err| err.message)?
            .ok_or("signed out of Epic")?;
        let uploads = cubby_epic::pack(game.key(), &session.account_id, &rules.folder, made, files);
        service
            .epic_client()
            .upload_save(&session, game.key(), &uploads)
            .map_err(|err| err.to_string())?;
        Ok(cubby_epic::save_name(made))
    }
}

/// The account's save files for `game` in Epic's cloud, with the session.
fn cloud_files(
    service: &Service,
    game: &GameId,
) -> Result<(cubby_epic::Session, cubby_epic::CloudFiles), String> {
    let session = service
        .fresh_session()
        .map_err(|err| err.message)?
        .ok_or("signed out of Epic")?;
    let files = service
        .epic_client()
        .cloud_files(&session, game.key())
        .map_err(|err| err.to_string())?;
    Ok((session, files))
}

impl Service {
    /// Where Epic's catalogue says `game` keeps its saves (`None`: it
    /// keeps none). Installed or not. The library sync keeps the
    /// catalogue's answer, asking again when Epic publishes a new build;
    /// only a game never asked about is asked here.
    pub(crate) fn catalog_saves(&self, game: &GameId) -> Result<Option<SaveRules>, String> {
        let item = self
            .library()
            .get(game)
            .and_then(|entry| entry.services.epic.clone())
            .ok_or("Cubby hasn't found this game in Epic's catalogue yet")?;
        let Some(session) = self.fresh_session().map_err(|err| err.message)? else {
            return Err("sign in to Epic to sync saves".into());
        };
        if let Some(catalog) = item.catalog {
            return Ok(catalog.saves.map(SaveRules::from));
        }
        let details = self
            .epic_client()
            .details(
                &session,
                &cubby_epic::LibraryItem {
                    app_name: game.key().to_owned(),
                    namespace: item.namespace,
                    catalog_item_id: item.catalog_item_id,
                },
            )
            .map_err(|err| err.to_string())?;
        Ok(details.cloud_saves)
    }
}
