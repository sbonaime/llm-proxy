#!/usr/bin/env python3
"""
Nom du fichier : surveiller-api.py
Description : Relève ce qui, chez Albert, OpenGateLLM ou vLLM, peut obliger
    à modifier llm-proxy : routes et paramètres de l'API, modèles et leurs
    champs, dernières releases, état des issues 641 et 1578.
Auteur : O. Booklage
Date : Octobre 2026
Licence : MIT

Le relevé sort en entier sur la sortie standard, toujours dans le même
ordre. Hermes le lance chaque jour en monitor_script : il compare lui-même
avec la veille et ne réveille l'agent que si le relevé a changé (voir
consigne-hermes.md).

Une source injoignable reprend ses lignes du relevé précédent, gardé dans
~/.local/state/surveiller-api/resume.txt, pour ne pas annoncer un faux
changement. La clé Albert est lue par `llm-proxy --key`.

    surveiller-api.py             relève
    surveiller-api.py --verifier  vérifie le script sans appeler personne

Installation sur la machine de veille, voir README.md (hermes n'accepte que
les scripts de son dossier) :

    echo 'exec python3 ~/Documents/CodeBerg/llm-proxy/scripts-test/veille/surveiller-api.py' \\
        > ~/.hermes/scripts/veille-llm-proxy.sh
    hermes cron create '15 8 * * *' --name veille-llm-proxy \\
        --monitor-script veille-llm-proxy.sh --deliver email \\
        --workdir ~/Documents/CodeBerg/llm-proxy \\
        "Appliquez la consigne de ~/Documents/CodeBerg/llm-proxy/scripts-test/veille/consigne-hermes.md."
"""

import json
import subprocess
import sys
import urllib.request
from datetime import datetime
from pathlib import Path

ALBERT = "https://albert.api.etalab.gouv.fr"
GITHUB = "https://api.github.com/repos/"
DOSSIER = Path.home() / ".local" / "state" / "surveiller-api"
LLM_PROXY = Path.home() / ".local" / "bin" / "llm-proxy"
# Le .env du service, que `llm-proxy --key` lit dans le répertoire courant.
DOSSIER_SERVICE = Path.home() / ".local" / "share" / "llm-proxy"
DELAI = 30


def lire_json(adresse, cle=None):
    """Télécharger une adresse et rendre son JSON."""
    en_tetes = {"User-Agent": "surveiller-api"}
    if cle:
        en_tetes["Authorization"] = "Bearer " + cle
    requete = urllib.request.Request(adresse, headers=en_tetes)
    with urllib.request.urlopen(requete, timeout=DELAI) as reponse:
        return json.load(reponse)


def resumer_openapi(openapi):
    """Rendre la version puis une ligne par route : méthode, chemin et
    paramètres. Un astérisque suit le nom d'un paramètre obligatoire.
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


def resumer_modeles(liste):
    """Rendre une ligne par modèle : identifiant, type et noms des champs.

    Les valeurs changeantes (date, coûts) sont écartées ; un champ nouveau,
    comme des capacités, se voit par son nom.
    """
    lignes = []
    for modele in sorted(liste["data"], key=lambda m: m["id"]):
        champs = ",".join(sorted(modele))
        lignes.append("%s %s %s" % (modele["id"], modele.get("type"), champs))
    return lignes


def modeles():
    """Lire les modèles d'Albert avec la clé du service llm-proxy."""
    cle = subprocess.run(
        [str(LLM_PROXY), "--key"], cwd=DOSSIER_SERVICE, capture_output=True,
        text=True, check=True, timeout=DELAI).stdout.strip()
    return resumer_modeles(lire_json(ALBERT + "/v1/models", cle))


def release(depot):
    """Rendre le nom de la dernière release d'un dépôt GitHub."""
    return [lire_json(GITHUB + depot + "/releases/latest")["tag_name"]]


def etat_issue(depot, numero):
    """Rendre l'état d'une issue GitHub : open ou closed."""
    return [lire_json("%s%s/issues/%d" % (GITHUB, depot, numero))["state"]]


# Chaque source préfixe ses lignes : en cas d'échec, on reprend les lignes
# du relevé précédent qui portent le même préfixe.
SOURCES = [
    ("albert ", lambda: resumer_openapi(lire_json(ALBERT + "/openapi.json"))),
    ("modèle ", modeles),
    ("release OpenGateLLM ", lambda: release("etalab-ia/OpenGateLLM")),
    ("release vLLM ", lambda: release("vllm-project/vllm")),
    # Fermée, elle annonce input_modalities : la table MODELES_VISION du
    # proxy peut partir.
    ("issue OpenGateLLM 641 (retirer MODELES_VISION) ",
     lambda: etat_issue("etalab-ia/OpenGateLLM", 641)),
    # Notre demande d'input_modalities dans /v1/models, ouverte le 2026-12-01.
    ("issue OpenGateLLM 1578 (retirer MODELES_VISION) ",
     lambda: etat_issue("etalab-ia/OpenGateLLM", 1578)),
]


def relever(sources, ancien):
    """Rendre les lignes préfixées de toutes les sources et les préfixes
    des sources en échec.

    GitHub limite les appels sans compte et Albert peut ne pas répondre :
    une source en échec reprend ses lignes du relevé précédent.
    """
    lignes = []
    echecs = []
    for prefixe, lire in sources:
        try:
            lignes += [prefixe + ligne for ligne in lire()]
        except Exception:
            lignes += [ligne for ligne in ancien if ligne.startswith(prefixe)]
            echecs.append(prefixe)
    return lignes, echecs


def noter_echecs(echecs):
    """Dater les sources en échec dans echecs.txt, lu par compte-rendu.py.

    Hors de la sortie, qui réveillerait hermes. Seules les 100 dernières
    lignes sont gardées.
    """
    fichier = DOSSIER / "echecs.txt"
    lignes = []
    if fichier.exists():
        lignes = fichier.read_text(encoding="utf-8").splitlines()
    date = datetime.now().astimezone().isoformat(timespec="seconds")
    lignes += [date + " " + prefixe.strip() for prefixe in echecs]
    fichier.write_text("\n".join(lignes[-100:]) + "\n", encoding="utf-8")


def verifier():
    """Contrôler les résumés et la reprise sur un petit exemple."""
    openapi = {"info": {"version": "0.9.2"}, "paths": {"/v1/me/usage": {
        "get": {"parameters": [{"name": "start_time", "required": True},
                               {"name": "limit"}]}}}}
    assert resumer_openapi(openapi) == [
        "version 0.9.2", "GET /v1/me/usage start_time* limit"]
    liste = {"data": [
        {"id": "gemma", "type": "image-text-to-text", "created": 2,
         "input_modalities": ["text", "image"]},
        {"id": "bge", "type": "text-embeddings-inference", "created": 1}]}
    assert resumer_modeles(liste) == [
        "bge text-embeddings-inference created,id,type",
        "gemma image-text-to-text created,id,input_modalities,type"]

    def tombe():
        raise OSError("injoignable")

    ancien = ["a 1", "b 2", "b 3", "c 4"]
    sources = [("a ", lambda: ["5"]), ("b ", tombe), ("d ", tombe)]
    assert relever(sources, ancien) == (["a 5", "b 2", "b 3"], ["b ", "d "])
    print("Vérification passée.")


def main():
    if "--verifier" in sys.argv:
        verifier()
        return

    fichier = DOSSIER / "resume.txt"
    ancien = []
    if fichier.exists():
        ancien = fichier.read_text(encoding="utf-8").splitlines()

    nouveau, echecs = relever(SOURCES, ancien)
    DOSSIER.mkdir(parents=True, exist_ok=True)
    fichier.write_text("\n".join(nouveau) + "\n", encoding="utf-8")
    if echecs:
        noter_echecs(echecs)
    print("\n".join(nouveau))


if __name__ == "__main__":
    main()
