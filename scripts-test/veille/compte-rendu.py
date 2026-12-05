#!/usr/bin/env python3
"""
Nom du fichier : compte-rendu.py
Description : Dit si la veille amont a tourné les sept derniers jours :
    passages, échecs, mails envoyés, sources injoignables, versions vues.
Auteur : O. Booklage
Date : Novembre 2026
Licence : MIT

Lancé chaque lundi par le cron de la machine de veille (voir README.md),
hors d'hermes : si la passerelle hermes tombe, la veille s'arrête sans mail
d'échec, ce compte rendu le dit. Seule l'absence du mail signale une machine
éteinte.

    compte-rendu.py             écrit le compte rendu
    compte-rendu.py --verifier  vérifie le script sur un petit exemple

Installation sur la machine de veille, une ligne de crontab (adresse à
remplacer) :

    0 9 * * 1 python3 $HOME/Documents/CodeBerg/llm-proxy/scripts-test/veille/compte-rendu.py | mail -a "Content-Type: text/plain; charset=UTF-8" -s "Veille llm-proxy : compte rendu" obooklage@free.fr
"""

import json
import sqlite3
import sys
from datetime import datetime, timedelta
from pathlib import Path

TACHE = "veille-llm-proxy"
HERMES = Path.home() / ".hermes" / "cron"
DOSSIER = Path.home() / ".local" / "state" / "surveiller-api"
JOURS = 7
VERSIONS = ("albert version ", "release ", "issue ")


def lire_tache():
    """Rendre la tâche de veille décrite dans jobs.json, ou None."""
    donnees = json.loads((HERMES / "jobs.json").read_text(encoding="utf-8"))
    taches = donnees["jobs"] if isinstance(donnees, dict) else donnees
    for tache in taches:
        if tache.get("name") == TACHE:
            return tache
    return None


def lire_passages(id_tache, depuis):
    """Rendre statut, issue et erreur de chaque passage depuis une date."""
    adresse = "file:%s?mode=ro" % (HERMES / "executions.db")
    base = sqlite3.connect(adresse, uri=True)
    try:
        return base.execute(
            "SELECT status, delivery_outcome, error FROM executions"
            " WHERE job_id = ? AND claimed_at >= ? ORDER BY claimed_at",
            (id_tache, depuis)).fetchall()
    finally:
        base.close()


def lire_lignes(nom):
    """Rendre les lignes d'un fichier du dossier de la veille."""
    fichier = DOSSIER / nom
    if not fichier.exists():
        return []
    return fichier.read_text(encoding="utf-8").splitlines()


def rediger(tache, passages, echecs, releve):
    """Rendre les lignes du compte rendu, la première dit s'il faut regarder.

    passages : (statut, issue, erreur) ; echecs : "date source" de la
    semaine ; releve : dernier relevé de surveiller-api.py.
    """
    if tache is None:
        return ["À regarder.",
                "La tâche hermes %s n'existe plus." % TACHE]
    echoues = [p for p in passages if p[0] == "failed"]
    mails = sum(1 for p in passages if p[1] == "delivered")
    sources = sorted({e.split(" ", 1)[1] for e in echecs})
    a_regarder = (len(passages) < JOURS or echoues or sources
                  or not tache.get("enabled", True))

    lignes = ["À regarder." if a_regarder else "Rien à signaler."]
    if not tache.get("enabled", True):
        lignes.append("La tâche est en pause.")
    lignes.append("Passages sur %d jours : %d, %d attendus."
                  % (JOURS, len(passages), JOURS))
    if echoues:
        lignes.append("Échecs : %d, le dernier : %s"
                      % (len(echoues), echoues[-1][2]))
    lignes.append("Mails envoyés : %d." % mails)
    changement = (tache.get("monitor_state") or {}).get("last_changed_at")
    lignes.append("Dernier changement du relevé : %s."
                  % (changement[:16].replace("T", " ") if changement
                     else "aucun"))
    if sources:
        lignes.append("Sources injoignables, relevé de la veille repris : "
                      + ", ".join(sources) + ".")
    lignes.append("")
    lignes += [ligne for ligne in releve if ligne.startswith(VERSIONS)]
    return lignes


def verifier():
    """Contrôler le compte rendu sur une semaine normale et une semaine à
    problèmes."""
    tache = {"enabled": True,
             "monitor_state": {"last_changed_at": "2026-11-17T21:57:08+01:00"}}
    releve = ["albert version 0.9.2", "albert GET /v1/models",
              "modèle bge-m3 x y", "release vLLM v0.34.0"]
    normale = rediger(tache, [("completed", "suppressed", None)] * 7, [],
                      releve)
    assert normale == [
        "Rien à signaler.", "Passages sur 7 jours : 7, 7 attendus.",
        "Mails envoyés : 0.",
        "Dernier changement du relevé : 2026-11-17 21:57.", "",
        "albert version 0.9.2", "release vLLM v0.34.0"]
    passages = [("completed", "delivered", None), ("failed", None, "boum")]
    echecs = ["2026-11-18T08:15:03+01:00 modèle",
              "2026-11-19T08:15:02+01:00 modèle"]
    mauvaise = rediger(tache, passages, echecs, releve)
    assert mauvaise[0] == "À regarder."
    assert "Échecs : 1, le dernier : boum" in mauvaise
    assert "Mails envoyés : 1." in mauvaise
    assert ("Sources injoignables, relevé de la veille repris : modèle."
            in mauvaise)
    assert rediger(None, [], [], [])[0] == "À regarder."
    print("Vérification passée.")


def main():
    if "--verifier" in sys.argv:
        verifier()
        return

    depuis = (datetime.now().astimezone() - timedelta(days=JOURS)).isoformat(
        timespec="seconds")
    tache = lire_tache()
    passages = lire_passages(tache["id"], depuis) if tache else []
    echecs = [ligne for ligne in lire_lignes("echecs.txt") if ligne >= depuis]
    print("\n".join(rediger(tache, passages, echecs,
                            lire_lignes("resume.txt"))))


if __name__ == "__main__":
    main()
