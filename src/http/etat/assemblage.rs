//! # Assemblage des pages locales
//!
//! Style, scripts et pied vivent dans des fichiers séparés pour rester
//! lisibles et vérifiables par leurs outils habituels (`node --check
//! index.js`), mais ils sont réunis au moment de servir : le proxy se déploie
//! en copiant un seul exécutable, il ne doit dépendre d'aucun répertoire de
//! ressources, et la page ne fait ainsi qu'une requête au lieu de quatre.

/// Page d'état, en fichiers séparés embarqués dans le binaire.
///
/// Le style et les scripts vivent à part pour rester lisibles et vérifiables par
/// leurs outils habituels (`node --check index.js` fonctionne directement), mais
/// ils sont réunis au moment de servir : le proxy se déploie en copiant un seul
/// exécutable, il ne doit dépendre d'aucun répertoire de ressources, et la page
/// ne fait ainsi qu'une requête au lieu de quatre.
pub(super) const SQUELETTE: &str = include_str!("index.html");
pub(super) const STYLE: &str = include_str!("index.css");
pub(super) const SCRIPT: &str = include_str!("index.js");

/// Commandes du bandeau (bascule de thème, vérification de version), communes
/// aux trois pages et chargées dans leur en-tête.
pub(super) const BANDEAU: &str = include_str!("bandeau.js");

/// Pied commun aux trois pages : version, auteurs, dépôt.
///
/// Assemblé à la compilation plutôt que rendu par le script : le bac à sable
/// n'interroge pas `/status` et n'aurait donc pas la version.
pub(super) const PIED: &str = concat!(
    "<footer class=\"pied\">",
    "<span><a href=\"https://codeberg.org/jbousquie/llm-proxy\" target=\"_blank\" rel=\"noopener\">llm-proxy</a> v",
    env!("CARGO_PKG_VERSION"),
    "</span>",
    "<span>compilé le ",
    env!("BUILD_DATE"),
    " (",
    env!("GIT_SHA"),
    ")</span>",
    "<span>Jérôme Bousquié (ut-capitole), Olivier Booklage (ac-bordeaux)</span>",
    "</footer>"
);

/// Bac à sable, page autonome qui reprend le style de la page d'état.
///
/// Son script tient en quelques dizaines de lignes et reste dans le fichier,
/// contrairement à celui de la page d'état.
pub(super) const CHAT: &str = include_str!("chat.html");

/// Journal en direct, page autonome elle aussi.
pub(super) const LOG: &str = include_str!("log.html");

/// Les pages locales, dans l'ordre du bandeau. Une seule source pour les
/// trois : un onglet ajouté ici paraît sur toutes.
pub(super) const PAGES: [(&str, &str); 3] = [("/", "status"), ("/log", "log"), ("/chat", "bac à sable")];

/// Bandeau de navigation. La page ouverte est marquée et n'est pas un lien
/// vers elle-même.
pub(super) fn nav(chemin_actif: &str) -> String {
    let onglets: String = PAGES
        .iter()
        .map(|(chemin, libelle)| {
            if *chemin == chemin_actif {
                format!(
                    "<span class=\"onglet actif\" aria-current=\"page\">{}</span>",
                    libelle
                )
            } else {
                format!("<a class=\"onglet\" href=\"{}\">{}</a>", chemin, libelle)
            }
        })
        .collect();
    // Le bouton de vérification ferme la rangée : pas une page, mais une
    // commande du même bandeau.
    format!(
        "<nav class=\"nav\">{}<button class=\"onglet\" id=\"maj\" type=\"button\" \
         title=\"Demander à Codeberg si une version plus récente est publiée\">màj ?</button></nav>",
        onglets
    )
}

/// Assemble la page à partir de ses fichiers.
pub(super) fn page_assemblee() -> String {
    SQUELETTE
        .replace("/*STYLE*/", STYLE)
        .replace("/*BANDEAU*/", BANDEAU)
        .replace("/*SCRIPT*/", SCRIPT)
        .replace("<!--NAV-->", &nav("/"))
        .replace("<!--PIED-->", PIED)
}

/// Assemble le bac à sable, qui n'emprunte que le style et la bascule.
pub(super) fn chat_assemblee() -> String {
    CHAT.replace("/*STYLE*/", STYLE)
        .replace("/*BANDEAU*/", BANDEAU)
        .replace("<!--NAV-->", &nav("/chat"))
        .replace("<!--PIED-->", PIED)
}

/// Assemble la page du journal, sur le même modèle que le bac à sable.
pub(super) fn log_assemblee() -> String {
    LOG.replace("/*STYLE*/", STYLE)
        .replace("/*BANDEAU*/", BANDEAU)
        .replace("<!--NAV-->", &nav("/log"))
        .replace("<!--PIED-->", PIED)
}
