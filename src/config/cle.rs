//! Clé Albert encodée au repos dans le `.env` (`ALBERT_API_KEY_CRYPT`).
//!
//! Un masque, pas un chiffrement : la valeur lue dans le fichier n'est plus
//! utilisable directement et échappe à un scan qui cherche `sk-...`. Un
//! programme qui rejoue le décodage de ce module retrouve la clé.

use anyhow::{bail, Context, Result};
use std::env;
use std::fs;
use std::io::Write;
use std::path::Path;
use tracing::{info, warn};

const PREFIXE: &str = "crypt:";
const MASQUE: &[u8] = b"llm-proxy";
const ILLISIBLE: &str = "ALBERT_API_KEY : valeur crypt: illisible, recoller la clé en clair";

/// XOR avec le masque, puis hexadécimal.
fn encoder(cle: &str) -> String {
    let hex: String = cle
        .bytes()
        .zip(MASQUE.iter().cycle())
        .map(|(octet, masque)| format!("{:02x}", octet ^ masque))
        .collect();
    format!("{PREFIXE}{hex}")
}

/// Lit `ALBERT_API_KEY` et la rend en clair : au démarrage et pour `--key`.
pub fn lire_cle_albert() -> Result<String> {
    let valeur = env::var("ALBERT_API_KEY").context(
        "ALBERT_API_KEY doit être défini dans le fichier .env ou dans les variables d'environnement",
    )?;
    decoder(&valeur)
}

/// Rend la clé en clair. Une valeur sans le préfixe passe telle quelle.
fn decoder(valeur: &str) -> Result<String> {
    let Some(hex) = valeur.trim().strip_prefix(PREFIXE) else {
        return Ok(valeur.to_string());
    };
    // Collecter en `Option` : une seule paire illisible donne `None`.
    let octets: Option<Vec<u8>> = hex
        .as_bytes()
        .chunks(2)
        .map(|paire| {
            let texte = std::str::from_utf8(paire)
                .ok()
                .filter(|texte| texte.len() == 2)?;
            u8::from_str_radix(texte, 16).ok()
        })
        .collect();
    let Some(octets) = octets.filter(|octets| !octets.is_empty()) else {
        bail!(ILLISIBLE);
    };
    let clair: Vec<u8> = octets
        .iter()
        .zip(MASQUE.iter().cycle())
        .map(|(octet, masque)| octet ^ masque)
        .collect();
    String::from_utf8(clair).context(ILLISIBLE)
}

/// Réécrit sous forme encodée la clé laissée en clair dans le `.env` chargé.
///
/// Un échec n'arrête pas le proxy : la clé reste en clair, le journal le dit.
pub fn encoder_dans_env() {
    let Ok(brute) = env::var("ALBERT_API_KEY") else {
        return;
    };
    if brute.trim().starts_with(PREFIXE) {
        return;
    }
    let (Some(chemin), Some(affiche)) = (super::fichier_config(), super::fichier_config_affiche())
    else {
        info!("ALBERT_API_KEY_CRYPT : pas de .env, clé laissée telle quelle");
        return;
    };
    match reecrire_fichier(chemin, &brute) {
        Ok(true) => info!("🔒 Clé Albert encodée dans {affiche}"),
        Ok(false) => {
            info!("ALBERT_API_KEY_CRYPT : aucune ligne ALBERT_API_KEY=<clé> reconnue dans {affiche}, clé laissée telle quelle")
        }
        Err(erreur) => {
            warn!("⚠  ALBERT_API_KEY_CRYPT : {erreur:#}, clé laissée en clair dans {affiche}")
        }
    }
}

/// `Ok(false)` si aucune ligne du fichier ne porte la clé en clair.
fn reecrire_fichier(chemin: &Path, cle: &str) -> Result<bool> {
    // Le fichier visé, pas le lien : le renommage remplacerait le lien.
    let chemin = fs::canonicalize(chemin)?;
    let Some(nouveau) = reecrire(&fs::read_to_string(&chemin)?, cle) else {
        return Ok(false);
    };
    let droits = fs::metadata(&chemin)?.permissions();
    if droits.readonly() {
        bail!("fichier en lecture seule");
    }
    // Fichier voisin puis renommage : une écriture coupée laisse le .env intact.
    // Le numéro du processus sépare deux instances lancées ensemble.
    let provisoire = chemin.with_extension(format!("crypt-tmp-{}", std::process::id()));
    let ecrire = || -> Result<()> {
        let mut fichier = fs::File::create(&provisoire)?;
        fichier.set_permissions(droits)?;
        fichier.write_all(nouveau.as_bytes())?;
        fichier.sync_all()?;
        fs::rename(&provisoire, &chemin)?;
        Ok(())
    };
    if let Err(erreur) = ecrire() {
        let _ = fs::remove_file(&provisoire);
        return Err(erreur);
    }
    Ok(true)
}

/// Remplace la ligne `ALBERT_API_KEY=` qui porte `cle` en clair, le reste du
/// fichier à l'octet près. `None` si aucune ligne ne la porte.
fn reecrire(contenu: &str, cle: &str) -> Option<String> {
    let mut trouvee = false;
    let mut sortie = String::new();
    for ligne in contenu.split_inclusive('\n') {
        let corps = ligne.trim_end_matches(['\r', '\n']);
        let valeur = corps
            .trim_start()
            .strip_prefix("ALBERT_API_KEY=")
            .map(|brute| brute.trim().trim_matches(['"', '\'']));
        if valeur == Some(cle) {
            trouvee = true;
            sortie.push_str("ALBERT_API_KEY=");
            sortie.push_str(&encoder(cle));
            sortie.push_str(ligne.strip_prefix(corps).unwrap_or(""));
        } else {
            sortie.push_str(ligne);
        }
    }
    if trouvee {
        Some(sortie)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLE: &str = "sk-abc123XYZ";

    #[test]
    fn aller_retour_et_valeur_masquee() {
        let encodee = encoder(CLE);
        assert!(encodee.starts_with(PREFIXE));
        assert!(!encodee.contains("sk-") && !encodee.contains("abc"));
        assert_eq!(decoder(&encodee).ok().as_deref(), Some(CLE));
    }

    #[test]
    fn valeur_claire_passe_telle_quelle() {
        assert_eq!(decoder(CLE).ok().as_deref(), Some(CLE));
    }

    #[test]
    fn valeur_illisible_est_refusee() {
        for valeur in ["crypt:", "crypt:abc", "crypt:zz", "crypt:éé"] {
            assert!(decoder(valeur).is_err(), "{valeur}");
        }
    }

    #[test]
    fn seule_la_ligne_de_la_cle_change() {
        let contenu = format!("# Clé\r\nALBERT_API_KEY=\"{CLE}\"\r\nPROXY_PORT=8080");
        let attendu = format!(
            "# Clé\r\nALBERT_API_KEY={}\r\nPROXY_PORT=8080",
            encoder(CLE)
        );
        assert_eq!(reecrire(&contenu, CLE), Some(attendu));
    }

    #[test]
    fn rien_a_reecrire_si_la_cle_est_ailleurs() {
        let encodee = format!("ALBERT_API_KEY={}\n", encoder(CLE));
        assert_eq!(reecrire(&encodee, CLE), None);
        assert_eq!(reecrire("ALBERT_API_KEY=autre\n", CLE), None);
    }

    #[test]
    fn fichier_reecrit_garde_ses_droits() -> Result<()> {
        let dossier = env::temp_dir().join(format!("llm-proxy-cle-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&dossier)?;
        let chemin = dossier.join(".env");
        fs::write(&chemin, format!("ALBERT_API_KEY={CLE}\n"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&chemin, fs::Permissions::from_mode(0o600))?;
        }

        assert!(reecrire_fichier(&chemin, CLE)?);
        let relu = fs::read_to_string(&chemin)?;
        let valeur = relu.trim().strip_prefix("ALBERT_API_KEY=").unwrap_or("");
        assert_eq!(decoder(valeur)?, CLE);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&chemin)?.permissions().mode() & 0o777, 0o600);
            // Lecture seule sans clé en clair : rien à faire, pas d'erreur.
            fs::set_permissions(&chemin, fs::Permissions::from_mode(0o400))?;
        }
        assert!(!reecrire_fichier(&chemin, CLE)?);

        fs::remove_dir_all(&dossier)?;
        Ok(())
    }
}
