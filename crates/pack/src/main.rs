//! Private compiler entry point. The public CLI owns input checks and atomic publication.
use std::{env, fs, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [input, output] = args.as_slice() else {
        return Err("usage: pobr-pack <verified-input.json> <new-directory>".into());
    };
    let bytes = fs::read(input)?;
    let (game, locales, catalog) = pobr_pack::compile(&bytes)?;
    let dir = PathBuf::from(output);
    fs::create_dir(&dir)?;
    fs::write(dir.join("game-pack.json"), serde_json::to_vec(&game)?)?;
    fs::write(dir.join("ui-catalog.json"), serde_json::to_vec(&catalog)?)?;
    for locale in locales {
        locale.validate_against(&game)?;
        fs::write(
            dir.join(format!("locale-{}.json", locale.meta.lang)),
            serde_json::to_vec(&locale)?,
        )?;
    }
    Ok(())
}
