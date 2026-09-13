//! # Relais du flux d'Albert vers le client
//!
//! Le proxy demande la réponse à Albert en flux et la relaie au fil de l'eau,
//! au lieu de l'attendre entière pour la découper ensuite ([`crate::streaming::openai`]
//! et [`crate::streaming::anthropic`], qui restent le chemin de repli quand
//! `STREAM_ENABLED=false`).
//!
//! Le partage est le suivant : **le texte part en direct, les appels d'outils
//! partent à la fin.** Un client n'affiche pas un appel d'outil au fil de l'eau
//! et les retenir permet de garder intact le pipeline de correction, qui
//! travaille sur une réponse complète. C'est aussi ce qui rend le portillon
//! nécessaire : Albert écrivant parfois ses appels d'outils dans le texte, il
//! faut retenir les quelques octets qui pourraient en ouvrir un.
//!
//! ```text
//! octets -> amont::DecodeurSse -> chunks -> accumulateur (réponse complète)
//!                                        -> portillon    (ce qui peut sortir)
//!                                        -> Emetteur     (protocole du client)
//! fin du flux : pipeline.apply(réponse) -> Evenement::Fin -> journaliser()
//! ```

mod accumulateur;
mod amont;
pub(crate) mod anthropic;
mod contrat;
mod etat;
pub(crate) mod openai;
mod portillon;
pub(crate) mod responses;

#[cfg(test)]
mod tests;

pub(crate) use contrat::{ChampRaisonnement, Contexte, Emetteur, Evenement};

use crate::sluicer::TICK_PING;
use axum::http::{header, HeaderValue};
use axum::response::Response;
use bytes::Bytes;
use etat::{reste_retenue, EtatFlux};
use futures_util::StreamExt;

/// Construit la réponse HTTP streamée à partir de la réponse d'Albert.
pub(crate) fn relayer<E>(
    reponse_amont: reqwest::Response,
    emetteur: E,
    contexte: Contexte,
) -> Response
where
    E: Emetteur + Send + 'static,
{
    let etat = EtatFlux::nouveau(reponse_amont, emetteur, contexte);

    let flux = futures_util::stream::unfold(etat, |mut etat| async move {
        loop {
            if etat.fini {
                return None;
            }

            // La fin est prête mais le quota ne l'est pas : on la retient en
            // faisant signe. Ce qui reste à attendre est repris à chaque tour.
            if etat.fin_retenue.is_some() {
                let demande = etat.contexte.backend.retenue(&etat.contexte.place);
                match reste_retenue(&mut etat.echeance_lissage, demande) {
                    Some((reste, cause)) => {
                        // L'annonce part avant le premier ping, sinon le client
                        // patiente quinze secondes avant de la lire.
                        let annonce = etat.ouvrir_retenue(reste, cause);
                        if !annonce.is_empty() {
                            return Some((Ok(annonce.into()), etat));
                        }
                        tokio::time::sleep(reste.min(TICK_PING)).await;
                        let ping = etat.emetteur.rendre(Evenement::Ping);
                        return Some((Ok::<Bytes, std::convert::Infallible>(ping.into()), etat));
                    }
                    None => {
                        let fin = etat.relacher();
                        return Some((Ok(fin.into()), etat));
                    }
                }
            }

            match etat.corps.next().await {
                Some(Ok(octets)) => {
                    let sortie = etat.progresser(&octets);
                    // Un paquet peut n'apporter que du texte retenu : dans ce
                    // cas rien ne sort et on attend le suivant, plutôt que
                    // d'émettre un morceau vide.
                    if !sortie.is_empty() {
                        return Some((Ok::<Bytes, std::convert::Infallible>(sortie.into()), etat));
                    }
                }
                Some(Err(erreur)) => {
                    let sortie = etat.interrompre(&erreur.to_string());
                    return Some((Ok(sortie.into()), etat));
                }
                None => {
                    let sortie = etat.clore();
                    // Rien à dire tout de suite : l'ouverture avait déjà eu
                    // lieu et le texte est déjà parti. On passe à la retenue
                    // sans envoyer un morceau vide.
                    if sortie.is_empty() {
                        continue;
                    }
                    return Some((Ok(sortie.into()), etat));
                }
            }
        }
    });

    // Response::new répond 200 ; les en-têtes se posent sans expect.
    let mut reponse = Response::new(axum::body::Body::from_stream(flux));
    let entetes = reponse.headers_mut();
    entetes.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/event-stream"),
    );
    entetes.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    entetes.insert(header::CONNECTION, HeaderValue::from_static("keep-alive"));
    reponse
}
