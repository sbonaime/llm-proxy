//! Les quotas du compte : lecture de `/v1/limits`, rangement par modèle et
//! plafond commun.

use super::super::plafonds::{
    plafond_applicable, quotas_par_routeur, SOURCE_COMPTE, SOURCE_PRUDENT,
};
use super::super::*;
use super::{routeur, sluicer_avec_rpm, sluicer_de_test};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// `/v1/limits` nomme le modèle de chaque quota, par son identifiant de
/// `/v1/models`. Forme de la PR OpenGateLLM 1334, fusionnée le 2026-11-13.
#[test]
fn les_quotas_de_v1_limits_nomment_le_modele() {
    let corps = r#"{"object":"list","data":[
        {"object":"model_limits","router_id":338,"model":"qwen3-coder-30b-a3b-instruct","limits":[
            {"type":"rpm","value":50,"remaining":49},
            {"type":"tpm","value":246000,"remaining":189880}]},
        {"object":"model_limits","router_id":337,"model":"gpt-oss-120b","limits":[
            {"type":"rpm","value":10,"remaining":10},
            {"type":"tpm","value":null,"remaining":0}]}
    ]}"#;

    let routeurs = quotas_par_routeur(corps).expect("corps lisible");
    assert_eq!(routeurs.len(), 2);
    assert_eq!(routeurs[0].modele, "qwen3-coder-30b-a3b-instruct");
    assert_eq!(routeurs[0].rpm, Some(50));
    assert_eq!(routeurs[0].tpm, Some(246_000));
    assert_eq!(routeurs[1].modele, "gpt-oss-120b");
    assert_eq!(routeurs[1].rpm, Some(10));
    // `value` nul : la limite ne s'applique pas.
    assert_eq!(routeurs[1].tpm, None);
}

/// Albert nomme les modèles par leur identifiant, le proxy par leur nom court.
#[test]
fn les_quotas_se_rangent_sous_le_nom_court() {
    let sluicer = sluicer_de_test();
    sluicer.plafonds.retenir_routeurs(vec![
        routeur("gpt-oss-120b", Some(10), Some(128_000)),
        routeur("qwen3-coder-30b-a3b-instruct", Some(50), Some(246_000)),
    ]);
    sluicer.declarer_modeles(vec![
        (
            "openweight-code".to_string(),
            vec!["qwen3-coder-30b-a3b-instruct".to_string()],
        ),
        (
            "openweight-large".to_string(),
            vec!["gpt-oss-120b".to_string()],
        ),
    ]);

    assert!(sluicer.plafonds.aligne());
    assert_eq!(sluicer.plafonds.tpm_de("openweight-large"), Some(128_000));
    assert_eq!(sluicer.plafonds.tpm_de("openweight-code"), Some(246_000));
    assert_eq!(sluicer.plafonds.rpm_connu("openweight-large"), Some(10));
}

#[tokio::test]
async fn le_releve_lit_v1_limits() {
    let serveur = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/limits"))
        .respond_with(ResponseTemplate::new(200).set_body_string(
            r#"{"data":[{"model":"gpt-oss-120b","limits":[{"type":"tpm","value":246000}]}]}"#,
        ))
        .mount(&serveur)
        .await;
    let sluicer = Sluicer::depuis(
        Client::new(),
        format!("{}/v1", serveur.uri()),
        "cle_de_test".to_string(),
        true,
        0,
        80,
        HashMap::new(),
    );

    let delai = sluicer.plafonds.resoudre_tpm().await;

    assert_eq!(delai, plafonds::RELEVE_PLAFONDS);
    assert_eq!(sluicer.plafonds.tpm_de("gpt-oss-120b"), Some(246_000));
}

#[test]
fn un_corps_illisible_ne_donne_pas_de_plafond() {
    assert!(quotas_par_routeur("pas du json").is_err());
    assert!(quotas_par_routeur(r#"{"object":"userInfo"}"#).is_err());
}

/// Chaque modèle prend son propre plafond. Valeurs mesurées le 2026-09-02.
#[test]
fn chaque_modele_prend_son_plafond_de_jetons() {
    let sluicer = sluicer_de_test();
    sluicer.plafonds.retenir_routeurs(vec![
        routeur("openweight-medium", Some(50), Some(128_000)),
        routeur("deepseek-v4-flash", Some(50), Some(246_000)),
        routeur("openweight-embeddings", Some(500), None),
    ]);
    sluicer.declarer_modeles(vec![
        ("openweight-medium".to_string(), Vec::new()),
        ("deepseek-v4-flash".to_string(), Vec::new()),
        ("openweight-embeddings".to_string(), Vec::new()),
    ]);

    assert_eq!(sluicer.plafonds.tpm_de("openweight-medium"), Some(128_000));
    assert_eq!(sluicer.plafonds.tpm_de("deepseek-v4-flash"), Some(246_000));
    // Sans plafond de jetons, aucune retenue.
    assert_eq!(sluicer.plafonds.tpm_de("openweight-embeddings"), None);
}

/// Un modèle sans plafond de jetons ne prend pas celui des autres.
#[test]
fn un_modele_sans_jetons_ne_retombe_pas_sur_le_plafond_commun() {
    let sluicer = sluicer_de_test();
    sluicer.plafonds.retenir_tpm(128_000, SOURCE_PRUDENT);
    sluicer.plafonds.retenir_routeurs(vec![
        routeur("openweight-medium", Some(50), Some(128_000)),
        routeur("openweight-embeddings", Some(500), None),
    ]);
    sluicer.declarer_modeles(vec![
        ("openweight-medium".to_string(), Vec::new()),
        ("openweight-embeddings".to_string(), Vec::new()),
    ]);

    assert!(sluicer.plafonds.aligne());
    assert_eq!(sluicer.plafonds.tpm_de("openweight-embeddings"), None);
    assert_eq!(sluicer.plafonds.tpm_de("openweight-medium"), Some(128_000));
}

/// Avant le premier relevé, le plafond commun vaut pour tous.
#[test]
fn avant_le_releve_le_plafond_commun_sert_a_tous() {
    let sluicer = sluicer_de_test();
    sluicer.plafonds.retenir_tpm(128_000, SOURCE_PRUDENT);

    assert!(!sluicer.plafonds.aligne());
    assert_eq!(sluicer.plafonds.tpm_de("deepseek-v4-flash"), Some(128_000));
}

/// `ALBERT_RPM` l'emporte sur le compte.
#[test]
fn le_compte_cede_a_la_configuration() {
    let sluicer = sluicer_avec_rpm(true, 0, HashMap::from([("m".to_string(), 7)]));

    sluicer.plafonds.retenir_routeurs(vec![
        routeur("m", Some(10), None),
        routeur("autre", Some(50), None),
    ]);
    assert_eq!(sluicer.plafonds.rpm_connu("autre"), Some(50));
    assert_eq!(sluicer.plafonds.rpm_connu("m"), Some(7));

    let poses = sluicer.plafonds.rpm_poses();
    assert_eq!(poses.len(), 2);
    let sources: Vec<&str> = poses.iter().map(|(_, pose)| pose.source).collect();
    assert!(sources.contains(&plafonds::SOURCE_COMPTE));
    assert!(sources.contains(&plafonds::SOURCE_CONFIG));
}

/// Depuis que le compte est hétérogène, abandonner tout contrôle laissait
/// partir les requêtes vers un 429 TPM. Le plus bas plafond est prudent : il ne
/// dépasse jamais le vrai, quel que soit le modèle visé.
#[test]
fn plusieurs_plafonds_donnent_le_plus_bas() {
    assert_eq!(
        plafond_applicable(&[128000, 246000]),
        (Some(128000), SOURCE_PRUDENT)
    );
    // Valeur unique : elle vaut pour tous, sans réserve à afficher.
    assert_eq!(plafond_applicable(&[246000]), (Some(246000), SOURCE_COMPTE));
    // Compte muet : rien à appliquer et la page doit le dire.
    assert_eq!(plafond_applicable(&[]), (None, SOURCE_PRUDENT));
}

/// Un relevé raté au démarrage (réseau pas prêt) attendait six heures.
#[tokio::test]
async fn un_releve_manque_se_retente_dans_la_minute() {
    let sluicer = sluicer_de_test();
    let delai = sluicer.plafonds.resoudre_tpm().await;
    assert!(delai <= std::time::Duration::from_secs(60));
}
