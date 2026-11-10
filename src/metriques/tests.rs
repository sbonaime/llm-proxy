//! Tests des compteurs d'activité : tri, plafonds de clients, agrégats.

use super::*;

fn appel(modele: &str) -> AppelAlbert<'_> {
    appel_de(modele, "test/1.0")
}

fn appel_de<'a>(modele: &'a str, client: &'a str) -> AppelAlbert<'a> {
    AppelAlbert {
        modele,
        client,
        jetons_entree: 100,
        jetons_sortie: 10,
        duree: Duration::from_millis(200),
        occupation_contexte_pct: Some(5),
        caracteres_sortie: 40,
    }
}

#[test]
fn les_modeles_sont_tries_par_sollicitation() {
    let metriques = Metriques::new();
    metriques.enregistrer_appel(appel("openweight-small"));
    for _ in 0..3 {
        metriques.enregistrer_appel(appel("openweight-code"));
    }

    let vue = metriques.instantane();
    assert_eq!(vue.modeles[0].modele, "openweight-code");
    assert_eq!(vue.modeles[0].requetes, 3);
    assert_eq!(vue.modeles[1].modele, "openweight-small");
}

#[test]
fn les_corrections_sont_comptees_par_type() {
    let metriques = Metriques::new();
    metriques.enregistrer_corrections("test", &["tool_calls_xml", "arguments_json_repares"]);
    metriques.enregistrer_corrections("test", &["tool_calls_xml"]);

    let vue = metriques.instantane();
    assert_eq!(vue.corrections_total, 3);
    assert_eq!(vue.corrections[0].nom, "tool_calls_xml");
    assert_eq!(vue.corrections[0].total, 2);
}

/// Deux clients sur le même modèle n'ont pas les mêmes besoins : celui qui
/// n'appelle pas d'outils traverse le pipeline sans rien déclencher. Sans
/// cette ventilation, la page attribue à tous ce qu'un seul a demandé.
#[test]
fn les_corrections_sont_ventilees_par_client() {
    let metriques = Metriques::new();

    metriques.enregistrer_appel(appel_de("openweight-code", "claude-cli/1.2"));
    metriques.enregistrer_appel(appel_de("openweight-code", "Charm-Crush/0.88"));
    metriques.enregistrer_corrections("claude-cli/1.2", &["tool_calls_xml", "system_replie"]);

    let vue = metriques.instantane();
    let corrections = |nom: &str| {
        vue.clients
            .iter()
            .find(|c| c.client == nom)
            .expect("client présent")
            .corrections
    };

    assert_eq!(corrections("claude-cli/1.2"), 2);
    assert_eq!(corrections("Charm-Crush/0.88"), 0);
}

/// Un client qui n'a jamais abouti garde ses corrections : elles se
/// perdaient si seule la table des appels aboutis créait les lignes.
#[test]
fn un_client_sans_appel_abouti_garde_ses_corrections() {
    let metriques = Metriques::new();
    metriques.enregistrer_corrections("Charm-Crush/0.88", &["outils_vides_retires"]);

    let vue = metriques.instantane();
    assert_eq!(vue.clients.len(), 1);
    assert_eq!(vue.clients[0].client, "Charm-Crush/0.88");
    assert_eq!(vue.clients[0].corrections, 1);
    assert_eq!(vue.clients[0].requetes, 0);
}

/// Une liste vide est le cas courant : la majorité des réponses n'a besoin
/// d'aucune correction et n'a donc pas à créer d'entrée.
#[test]
fn aucune_correction_ne_cree_aucune_ligne() {
    let metriques = Metriques::new();
    metriques.enregistrer_corrections("test", &[]);

    let vue = metriques.instantane();
    assert!(vue.corrections.is_empty());
    assert_eq!(vue.corrections_total, 0);
}

/// Le taux de correction ne peut pas dépasser 100 %. Il le faisait quand le
/// dénominateur comptait les appels aboutis : une requête corrigée puis
/// refusée par Albert augmentait le numérateur sans toucher au diviseur.
#[test]
fn le_taux_de_correction_ne_depasse_pas_cent_pour_cent() {
    let metriques = Metriques::new();

    // Deux requêtes préparées, toutes deux corrigées, mais une seule
    // aboutit chez Albert.
    for _ in 0..2 {
        metriques.enregistrer_requete_traitee();
        metriques.enregistrer_corrections("test", &["identifiants_conformes"]);
    }
    metriques.enregistrer_appel(appel("openweight-code"));

    let vue = metriques.instantane();
    assert_eq!(vue.requetes_traitees, 2);
    assert_eq!(vue.corrections[0].total, 2);
    // 2 / 2 = 100 % et non 2 / 1 = 200 %.
    assert!(vue.corrections[0].total <= vue.requetes_traitees);
}

#[test]
fn les_abandons_sont_distingues_des_autres_erreurs() {
    let metriques = Metriques::new();
    metriques.enregistrer_erreur_client(429, true);
    metriques.enregistrer_erreur_client(429, true);
    metriques.enregistrer_erreur_client(502, false);

    let vue = metriques.instantane();
    assert_eq!(vue.reprises_coupees, 2);
    assert_eq!(vue.erreurs_client[0].nom, "429");
    assert_eq!(vue.erreurs_client[0].total, 2);
}

/// Le cas qui motive la dimension client : deux agents sur un seul modèle.
#[test]
fn deux_clients_sur_le_meme_modele_restent_distincts() {
    let metriques = Metriques::new();
    metriques.enregistrer_appel(appel_de("openweight-code", "Charm-Crush/0.88.0"));
    for _ in 0..3 {
        metriques.enregistrer_appel(appel_de("openweight-code", "claude-cli/1.2.3"));
    }

    let vue = metriques.instantane();
    assert_eq!(vue.modeles.len(), 1);
    assert_eq!(vue.modeles[0].requetes, 4);
    // Trié par consommation de la dernière minute : le plus gourmand devant.
    assert_eq!(vue.clients[0].client, "claude-cli/1.2.3");
    assert_eq!(vue.clients[0].requetes, 3);
    assert_eq!(vue.clients[1].client, "Charm-Crush/0.88.0");
    assert_eq!(vue.clients[1].requetes, 1);
}

#[test]
fn les_clients_surnumeraires_sont_regroupes() {
    let metriques = Metriques::new();
    for i in 0..CLIENTS_MAX + 5 {
        metriques.enregistrer_appel(appel_de("m", &format!("client-{i}")));
    }

    let vue = metriques.instantane();
    assert_eq!(vue.clients.len(), CLIENTS_MAX + 1);
    let autres = vue.clients.iter().find(|c| c.client == CLIENT_AUTRES);
    assert_eq!(autres.map(|c| c.requetes), Some(5));
}

#[test]
fn le_user_agent_est_reduit_a_son_premier_jeton() {
    assert_eq!(
        client_depuis_user_agent(Some("Charm-Crush/0.88.0 (https://charm.land/crush)")),
        "Charm-Crush/0.88.0"
    );
    assert_eq!(client_depuis_user_agent(None), CLIENT_INCONNU);
    assert_eq!(client_depuis_user_agent(Some("   ")), CLIENT_INCONNU);
    assert_eq!(client_depuis_user_agent(Some(&"x".repeat(200))).len(), 60);
}

#[test]
fn un_proxy_sans_trafic_a_un_instantane_vide() {
    let vue = Metriques::new().instantane();
    assert!(vue.modeles.is_empty());
    assert!(vue.clients.is_empty());
    assert!(vue.corrections.is_empty());
    assert!(vue.refus_429.is_empty());
    assert!(vue.endpoints.is_empty());
}

/// Les seaux horaires sont tenus à part des compteurs par modèle : la vue doit
/// les rattacher à la bonne ligne, faute de quoi la disponibilité reste muette
/// alors qu'elle est mesurée.
#[test]
fn la_disponibilite_suit_le_modele_jusqu_a_la_vue() {
    let metriques = Metriques::new();
    metriques.enregistrer_appel(appel("openweight-large"));
    metriques.enregistrer_appel(appel("openweight-large"));
    metriques.enregistrer_requete_en_panne("openweight-large");
    metriques.enregistrer_requete_refusee("openweight-large");
    metriques.enregistrer_appel(appel("openweight-code"));

    let vue = metriques.instantane();
    let large = vue
        .modeles
        .iter()
        .find(|ligne| ligne.modele == "openweight-large")
        .expect("le modèle appelé est dans la vue");
    assert_eq!(large.dispo.aboutis_jour, 2);
    assert_eq!(large.dispo.pannes_jour, 1);
    assert_eq!(large.dispo.refus_jour, 1);
    // Deux requêtes sur trois n'ont rien rencontré ; le 429 ne compte pas.
    assert_eq!(large.dispo.jour_pct, Some(66));

    let code = vue
        .modeles
        .iter()
        .find(|ligne| ligne.modele == "openweight-code")
        .expect("le second modèle aussi");
    assert_eq!(
        code.dispo.jour_pct,
        Some(100),
        "la panne du voisin ne le touche pas"
    );
}

/// Le ruban d'un modèle, tel que la vue le rend.
fn ruban_de(metriques: &Metriques, modele: &str) -> Vec<Issue> {
    metriques
        .instantane()
        .modeles
        .into_iter()
        .find(|ligne| ligne.modele == modele)
        .map(|ligne| ligne.ruban.iter().map(|pastille| pastille.issue).collect())
        .unwrap_or_default()
}

#[test]
fn le_ruban_garde_les_echanges_dans_l_ordre() {
    let metriques = Metriques::new();
    metriques.enregistrer_appel(appel("openweight-large"));
    metriques.enregistrer_requete_refusee("openweight-large");
    metriques.enregistrer_requete_en_panne("openweight-large");
    metriques.enregistrer_flux_coupe("openweight-large");
    metriques.enregistrer_appel(appel("openweight-code"));

    assert_eq!(
        ruban_de(&metriques, "openweight-large"),
        vec![Issue::Abouti, Issue::Refus, Issue::Panne, Issue::Coupe]
    );
    assert_eq!(ruban_de(&metriques, "openweight-code"), vec![Issue::Abouti]);
}

#[test]
fn le_ruban_ne_garde_que_les_derniers_echanges() {
    let metriques = Metriques::new();
    metriques.enregistrer_requete_en_panne("m");
    for _ in 0..RUBAN_MAX {
        metriques.enregistrer_appel(appel("m"));
    }

    let ruban = ruban_de(&metriques, "m");
    assert_eq!(ruban.len(), RUBAN_MAX);
    assert!(
        !ruban.contains(&Issue::Panne),
        "la plus ancienne est sortie"
    );
}

/// La page lit ces quatre mots : les changer la casserait sans bruit.
#[test]
fn les_issues_du_ruban_portent_leur_nom_en_json() {
    let noms = serde_json::to_value([Issue::Abouti, Issue::Refus, Issue::Panne, Issue::Coupe])
        .expect("JSON");
    assert_eq!(
        noms,
        serde_json::json!(["abouti", "refus", "panne", "coupe"])
    );
}
