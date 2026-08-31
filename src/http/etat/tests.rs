//! Tests des pages locales : garde sur le bouclage, assemblage des trois
//! fichiers, et concordance entre le JSON servi et ce que le script y lit.

use super::assemblage::{nav, page_assemblee, CHAT, LOG, PAGES, SCRIPT, SQUELETTE};
use super::*;

#[test]
fn le_bouclage_ipv4_et_ipv6_est_accepte() {
    assert!(refus_hors_bouclage("127.0.0.1:52000".parse().unwrap()).is_none());
    assert!(refus_hors_bouclage("127.0.0.53:52000".parse().unwrap()).is_none());
    assert!(refus_hors_bouclage("[::1]:52000".parse().unwrap()).is_none());
}

#[test]
fn une_adresse_de_reseau_local_est_refusee() {
    for adresse in ["192.168.1.20:52000", "10.0.0.5:52000", "172.16.3.1:52000"] {
        let refus = refus_hors_bouclage(adresse.parse().unwrap());
        assert_eq!(
            refus.map(|reponse| reponse.status()),
            Some(StatusCode::FORBIDDEN),
            "adresse {}",
            adresse
        );
    }
}

#[test]
fn une_adresse_publique_est_refusee() {
    assert!(refus_hors_bouclage("203.0.113.7:52000".parse().unwrap()).is_some());
}

/// Les pages sont embarquées : elles ne doivent charger aucune ressource
/// externe, qu'un proxy sur une machine sans accès réseau n'obtiendrait
/// pas, et qui exposerait au passage la consultation à un tiers.
///
/// Ce sont les chargements automatiques qui sont proscrits, pas les liens :
/// un `<a href>` vers la documentation ne part qu'au clic, et l'utilisateur
/// sait alors qu'il quitte sa machine.
#[test]
fn la_page_est_autonome() {
    const CHARGEMENTS_EXTERNES: [&str; 5] = [
        "<script src",
        "@import",
        "url(http",
        "src=\"http",
        "fetch(\"http",
    ];

    for page in [page_assemblee(), chat_assemblee(), log_assemblee()] {
        assert!(page.contains("<html"));
        for motif in CHARGEMENTS_EXTERNES {
            assert!(
                !page.contains(motif),
                "ressource externe chargée : {}",
                motif
            );
        }
        // Les `<link>` ne sont pas proscrits en bloc : la favicon en est un,
        // et son image est dans son propre attribut. Ce qui est proscrit,
        // c'est celui qui irait chercher un fichier ailleurs.
        for balise in page.split("<link").skip(1) {
            let balise = balise.split('>').next().unwrap_or_default();
            assert!(
                balise.contains("href=\"data:"),
                "link vers une ressource externe : <link{}>",
                balise
            );
        }
    }
}

/// Le script lit l'état par `etat.<chemin>` : un champ absent du JSON donne
/// `undefined`, qui se propage en `NaN` ou en `undefined` affiché, sans que
/// rien n'échoue. Le cas s'est produit deux fois, une mesure oubliée à la
/// sérialisation puis un champ déplacé de `proxy` vers la racine. La
/// correspondance se vérifie donc ici plutôt qu'à l'oeil sur la page.
///
/// Le chemin entier est suivi, et non son premier segment : c'est le second
/// qui manquait la dernière fois.
#[test]
fn le_script_ne_lit_que_des_champs_reellement_servis() {
    let servis = serde_json::to_value(corps_de_reference()).expect("corps sérialisable");

    for chemin in chemins_lus_par_le_script() {
        let mut courant = &servis;
        for segment in chemin.split('.') {
            courant = courant.get(segment).unwrap_or_else(|| {
                panic!("le script lit `etat.{}`, que /status ne sert pas", chemin)
            });
        }
    }
}

/// Corps de `/status` de même forme que celui du handler, valeurs vides.
fn corps_de_reference() -> CorpsStatus {
    CorpsStatus {
        proxy: json!({ "version": "", "commit": "", "compile_le": "", "nom": "" }),
        backend: json!({ "url": "", "retry_actif": false, "panne": null }),
        config: json!({
            "flux": false,
            "prefixe_modeles": false,
            "passthrough": false,
            "repli_defaut": "",
            "raisonnement": "",
            "timeout_secs": 0,
        }),
        tpm_plafond: json!(null),
        sluicer: crate::sluicer::Sluicer::pour_test().instantane(),
        throttle: Vec::new(),
        fenetres_contexte: Vec::new(),
        activite: crate::metriques::Metriques::new().instantane(),
    }
}

/// Méthodes JavaScript appelées sur une valeur lue : elles terminent un
/// chemin sans en faire partie.
const METHODES_JS: [&str; 8] = [
    "map", "reduce", "filter", "find", "forEach", "some", "join", "length",
];

/// Relève les chemins `etat.<a>.<b>` du script, sans dépendre d'un moteur
/// d'expressions régulières que le projet n'embarque pas.
fn chemins_lus_par_le_script() -> Vec<String> {
    let mut chemins: Vec<String> = Vec::new();

    for morceau in SCRIPT.split("etat.").skip(1) {
        let brut: String = morceau
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '.')
            .collect();

        let segments: Vec<&str> = brut
            .split('.')
            .filter(|s| !s.is_empty())
            .take_while(|s| !METHODES_JS.contains(s))
            .collect();

        if segments.is_empty() {
            continue;
        }
        let chemin = segments.join(".");
        if !chemins.contains(&chemin) {
            chemins.push(chemin);
        }
    }

    assert!(
        chemins.len() > 5,
        "relevé suspect : {} chemin(s) seulement",
        chemins.len()
    );
    chemins
}

/// Un marqueur mal orthographié laisserait une page sans style ni script,
/// visuellement cassée mais servie avec un 200 : l'assemblage se vérifie.
#[test]
fn l_assemblage_reunit_les_trois_fichiers() {
    let page = page_assemblee();

    assert!(
        !page.contains("/*STYLE*/"),
        "marqueur de style non remplacé"
    );
    assert!(
        !page.contains("/*SCRIPT*/"),
        "marqueur de script non remplacé"
    );
    assert!(
        !page.contains("/*BANDEAU*/"),
        "marqueur des commandes du bandeau non remplacé"
    );
    // Un fragment propre à chaque fichier, pour constater sa présence.
    assert!(page.contains("--fond:"), "le style n'a pas été inséré");
    assert!(
        page.contains("afficherQuota"),
        "le script n'a pas été inséré"
    );
    assert!(page.len() > SQUELETTE.len());

    // Le bouton de bascule et son écouteur voyagent ensemble : l'un sans
    // l'autre laisse un bouton mort, servi avec un 200 comme le reste.
    for page in [page_assemblee(), chat_assemblee(), log_assemblee()] {
        assert!(
            !page.contains("/*STYLE*/"),
            "marqueur de style non remplacé"
        );
        assert!(
            !page.contains("/*BANDEAU*/"),
            "marqueur des commandes du bandeau non remplacé"
        );
        assert!(page.contains("--fond:"), "le style n'a pas été inséré");
        assert!(
            !page.contains("<!--PIED-->"),
            "marqueur de pied non remplacé"
        );
        // Sans favicon déclarée, le navigateur demande /favicon.ico de
        // lui-même et récolte un 404 dans la console.
        assert!(
            !page.contains("<!--ICONE-->"),
            "marqueur de favicon non remplacé"
        );
        assert!(
            page.contains("rel=\"icon\""),
            "la favicon n'a pas été insérée"
        );
        // Le même signe que la page de présentation, branche `pages` : deux
        // points bleus et la pastille verte du pouls. Une branche n'est pas
        // vérifiable depuis l'autre, ce contrôle fige donc le dessin pour que
        // le remplacer soit un geste délibéré et visible au diff.
        for forme in ["fill='%2310131a'", "fill='%236ea8fe'", "fill='%235ec27a'"] {
            assert!(
                page.contains(forme),
                "favicon divergente de celle de la branche pages : {} manquant",
                forme
            );
        }
        assert!(page.contains("Booklage"), "le pied n'a pas été inséré");
        assert!(page.contains("id=\"bascule\""), "bouton de bascule absent");
        assert!(
            page.contains("id=\"maj\""),
            "bouton de vérification de version absent"
        );
        assert!(
            page.contains("colorScheme"),
            "la bascule n'a pas été insérée"
        );
        assert!(
            !page.contains("<!--NAV-->"),
            "marqueur de navigation non remplacé"
        );
    }
}

/// Le bandeau des trois pages : chacune porte les trois onglets, et se
/// marque elle-même. Un onglet manquant enfermerait l'utilisateur sur la
/// page ouverte, sans rien d'autre qu'un 200 pour le signaler.
#[test]
fn chaque_page_porte_les_trois_onglets_et_se_marque() {
    for (chemin, page) in [
        ("/", page_assemblee()),
        ("/chat", chat_assemblee()),
        ("/log", log_assemblee()),
    ] {
        for (_, libelle) in PAGES {
            assert!(
                page.contains(libelle),
                "onglet \"{}\" absent de la page {}",
                libelle,
                chemin
            );
        }

        let actif = nav(chemin);
        assert!(
            page.contains(&actif),
            "la page {} ne se marque pas comme ouverte",
            chemin
        );
        assert_eq!(
            page.matches("onglet actif").count(),
            1,
            "la page {} marque plusieurs onglets",
            chemin
        );
    }
}

/// Le bac à sable n'appelle que des endpoints réellement montés : une route
/// renommée d'un côté casserait la page en silence, avec un 404 visible
/// seulement à l'usage. Les deux côtés sont donc lus à la source, faute de
/// pouvoir énumérer les routes d'un `Router` axum.
#[test]
fn le_bac_a_sable_n_appelle_que_des_routes_montees() {
    const ROUTES_DECLAREES: &str = include_str!("../mod.rs");

    for route in ["/v1/models", "/v1/chat/completions"] {
        let cite = format!("\"{}\"", route);
        assert!(
            CHAT.contains(&cite),
            "le bac à sable n'appelle plus {}",
            route
        );
        assert!(
            ROUTES_DECLAREES.contains(&cite),
            "le bac à sable appelle {}, que le routeur ne monte pas",
            route
        );
    }
}

/// Même vérification pour la page du journal et pour les onglets : tout
/// chemin cité par le bandeau ou par le script doit être monté.
#[test]
fn les_pages_locales_ne_citent_que_des_routes_montees() {
    const ROUTES_DECLAREES: &str = include_str!("../mod.rs");

    assert!(
        LOG.contains("\"/journal\""),
        "la page du journal ne lit plus /journal"
    );

    for (chemin, _) in PAGES {
        let cite = format!("\"{}\"", chemin);
        assert!(
            ROUTES_DECLAREES.contains(&cite),
            "le bandeau pointe vers {}, que le routeur ne monte pas",
            chemin
        );
    }
    assert!(
        ROUTES_DECLAREES.contains("\"/journal\""),
        "la page du journal appelle /journal, que le routeur ne monte pas"
    );
}
