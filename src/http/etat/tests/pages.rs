//! Les trois pages servies : autonomie, assemblage, bandeau et routes citées.

use super::super::assemblage::{nav, page_assemblee, CHAT, LOG, PAGES, SQUELETTE};
use super::super::*;

/// Les pages sont embarquées : elles ne doivent charger aucune ressource
/// externe, qu'un proxy sur une machine sans accès réseau n'obtiendrait
/// pas et qui exposerait au passage la consultation à un tiers.
///
/// Ce sont les chargements automatiques qui sont proscrits, pas les liens :
/// un `<a href>` vers la documentation ne part qu'au clic et l'utilisateur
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
        // Les `<link>` ne sont pas proscrits en bloc : la favicon en est un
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

/// Le bandeau des trois pages : chacune porte les trois onglets et se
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

/// La page d'état se partage en deux vues, désignées par le hash de l'URL.
#[test]
fn la_page_d_etat_porte_ses_deux_vues() {
    let page = page_assemblee();
    for vue in ["vue-direct", "vue-bilan"] {
        assert!(
            page.contains(&format!("id=\"{vue}\"")),
            "grille {vue} absente"
        );
        assert!(
            page.contains(&format!("href=\"#{vue}\"")),
            "onglet {vue} absent"
        );
    }
}

/// Le bac à sable n'appelle que des endpoints réellement montés : une route
/// renommée d'un côté casserait la page en silence, avec un 404 visible
/// seulement à l'usage. Les deux côtés sont donc lus à la source, faute de
/// pouvoir énumérer les routes d'un `Router` axum.
#[test]
fn le_bac_a_sable_n_appelle_que_des_routes_montees() {
    const ROUTES_DECLAREES: &str = include_str!("../../routeur.rs");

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
    const ROUTES_DECLAREES: &str = include_str!("../../routeur.rs");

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
