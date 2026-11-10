#!/usr/bin/env python3
"""
Nom du fichier : surveiller-api.py
Description : Compare l'API d'Albert à son dernier relevé et prévient quand
    la version, une route ou un paramètre change.
Auteur : O. Booklage
Date : Octobre 2026
Licence : MIT

À lancer une fois par jour. Sans changement, le script ne dit rien.
Le relevé est gardé dans ~/.local/state/surveiller-api/resume.txt.
Pour être prévenu sur Discord, poser l'adresse d'un webhook dans le
fichier "webhook" du même dossier. Sans lui, l'écart sort sur la sortie
standard.

    surveiller-api.py             relève et compare
    surveiller-api.py --verifier  vérifie le script sans appeler personne
"""

import difflib
import json
import sys
import urllib.request
from pathlib import Path

OPENAPI = "https://albert.api.etalab.gouv.fr/openapi.json"
RELEASE = "https://api.github.com/repos/etalab-ia/OpenGateLLM/releases/latest"
DOSSIER = Path.home() / ".local" / "state" / "surveiller-api"
PREFIXE_RELEASE = "release OpenGateLLM "
# Fermée, elle annonce input_modalities : la table MODELES_VISION du proxy
# peut partir.
ISSUE_VISION = "https://api.github.com/repos/etalab-ia/OpenGateLLM/issues/641"
PREFIXE_ISSUE_VISION = "issue OpenGateLLM 641 (retirer MODELES_VISION) "
# Un message Discord est limité à 2000 caractères.
TAILLE_MESSAGE = 1900
DELAI = 30


def lire_json(adresse):
    """Télécharger une adresse et rendre son JSON."""
    requete = urllib.request.Request(
        adresse, headers={"User-Agent": "surveiller-api"})
    with urllib.request.urlopen(requete, timeout=DELAI) as reponse:
        return json.load(reponse)


def resumer(openapi):
    """Rendre une ligne par route : méthode, chemin et paramètres.

    Un astérisque suit le nom d'un paramètre obligatoire.
    """
    lignes = ["version " + openapi["info"]["version"]]
    for chemin, methodes in sorted(openapi["paths"].items()):
        for methode, detail in sorted(methodes.items()):
            if not isinstance(detail, dict):
                continue
            noms = []
            for parametre in detail.get("parameters", []):
                marque = "*" if parametre.get("required") else ""
                noms.append(parametre["name"] + marque)
            ligne = methode.upper() + " " + chemin + " " + " ".join(noms)
            lignes.append(ligne.rstrip())
    return lignes


def ligne_github(adresse, champ, prefixe, ancien):
    """Rendre une ligne tirée d'un champ de l'API GitHub.

    GitHub limite les appels sans compte : en cas d'échec, la ligne du
    relevé précédent est gardée pour ne pas annoncer un faux changement.
    """
    try:
        return prefixe + lire_json(adresse)[champ]
    except Exception:
        for ligne in ancien:
            if ligne.startswith(prefixe):
                return ligne
        return prefixe + "inconnue"


def ecart(ancien, nouveau):
    """Rendre les lignes retirées (-) et ajoutées (+) entre deux relevés."""
    lignes = []
    for ligne in difflib.unified_diff(ancien, nouveau, n=0, lineterm=""):
        en_tete = ligne.startswith(("---", "+++", "@@"))
        if not en_tete:
            lignes.append(ligne)
    return lignes


def prevenir(message):
    """Afficher le message et l'envoyer sur Discord si un webhook est posé."""
    print(message)
    fichier = DOSSIER / "webhook"
    if not fichier.exists():
        return
    corps = json.dumps({"content": message[:TAILLE_MESSAGE]}).encode("utf-8")
    requete = urllib.request.Request(
        fichier.read_text(encoding="utf-8").strip(), data=corps,
        headers={"Content-Type": "application/json",
                 "User-Agent": "surveiller-api"})
    with urllib.request.urlopen(requete, timeout=DELAI):
        pass


def verifier():
    """Contrôler le résumé et l'écart sur un petit exemple."""
    avant = {"info": {"version": "0.7.0"}, "paths": {"/v1/me/usage": {"get": {
        "parameters": [{"name": "start_time", "required": True},
                       {"name": "limit"}]}}}}
    apres = {"info": {"version": "0.8.0"}, "paths": {"/v1/me/usage": {"get": {
        "parameters": [{"name": "start_time", "required": True},
                       {"name": "end_time", "required": True}]}}}}
    assert resumer(avant) == ["version 0.7.0",
                              "GET /v1/me/usage start_time* limit"]
    assert ecart(resumer(avant), resumer(apres)) == [
        "-version 0.7.0",
        "-GET /v1/me/usage start_time* limit",
        "+version 0.8.0",
        "+GET /v1/me/usage start_time* end_time*"]
    assert ecart(resumer(avant), resumer(avant)) == []
    print("Vérification passée.")


def main():
    if "--verifier" in sys.argv:
        verifier()
        return

    fichier = DOSSIER / "resume.txt"
    ancien = []
    if fichier.exists():
        ancien = fichier.read_text(encoding="utf-8").splitlines()

    nouveau = resumer(lire_json(OPENAPI))
    nouveau.append(ligne_github(RELEASE, "tag_name", PREFIXE_RELEASE, ancien))
    nouveau.append(
        ligne_github(ISSUE_VISION, "state", PREFIXE_ISSUE_VISION, ancien))

    DOSSIER.mkdir(parents=True, exist_ok=True)
    fichier.write_text("\n".join(nouveau) + "\n", encoding="utf-8")

    if not ancien:
        print("Premier relevé : %d lignes gardées." % len(nouveau))
        return
    changements = ecart(ancien, nouveau)
    if changements:
        prevenir("L'API d'Albert a changé :\n" + "\n".join(changements))


if __name__ == "__main__":
    main()
