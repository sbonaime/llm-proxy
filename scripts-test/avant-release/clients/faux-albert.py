#!/usr/bin/env python3
"""
Nom du fichier : faux-albert.py
Description : Faux Albert pour clients.sh. À une requête qui déclare des
    outils, il répond par une phrase d'annonce puis un appel à un outil que
    le client ne connaît pas.
Auteur : O. Booklage
Date : Octobre 2026
Licence : MIT

Chaque requête de chat laisse un mot dans le journal :
    appel   l'appel à l'outil inconnu est parti
    suite   le client a répondu à cet appel, le tour se termine
    annexe  requête sans outils, un titre de session par exemple

    faux-albert.py PORT JOURNAL
"""

import json
import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

OUTIL_ABSENT = "outil_absent_du_client"
# Un modèle annonce souvent son appel par une phrase.
ANNONCE = "Lisons le fichier :\n\n"
MODELES = ["openweight-code", "openweight-small", "openweight-medium",
           "openweight-large"]
USAGE = {"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15}
# Plafonds assez hauts pour que le régulateur ne retienne rien.
PLAFONDS = {"rpm": 10_000, "tpm": 100_000_000}


def choisir(corps):
    """Rendre le mot du journal et le message de l'assistant."""
    if not corps.get("tools"):
        return "annexe", {"content": "ok"}
    if any(m.get("role") == "tool" for m in corps.get("messages", [])):
        return "suite", {"content": "Essai terminé."}
    appel = {"index": 0, "id": "call_essai0001", "type": "function",
             "function": {"name": OUTIL_ABSENT, "arguments": "{}"}}
    return "appel", {"content": ANNONCE, "tool_calls": [appel]}


def modeles():
    """La liste de /v1/models, dans la forme d'Albert."""
    return {"object": "list", "data": [
        {"id": f"essai/{nom}", "object": "model", "type": "text-generation",
         "aliases": [nom], "max_context_length": 131072, "created": rang}
        for rang, nom in enumerate(MODELES, 1)]}


def limites():
    """Les plafonds de /v1/limits, un routeur par modèle, nommé."""
    return {"object": "list", "data": [
        {"object": "model_limits", "router_id": rang, "model": f"essai/{nom}",
         "limits": [{"type": genre, "value": valeur, "remaining": valeur}
                    for genre, valeur in PLAFONDS.items()]}
        for rang, nom in enumerate(MODELES, 1)]}


class FauxAlbert(BaseHTTPRequestHandler):
    """Les quatre routes que le proxy appelle."""

    def log_message(self, format, *args):
        """Ne rien écrire : le journal suffit."""

    def envoyer(self, statut, type_contenu, corps):
        """Répondre puis fermer la connexion."""
        self.send_response(statut)
        self.send_header("Content-Type", type_contenu)
        self.end_headers()
        self.wfile.write(corps.encode())

    def do_GET(self):
        chemin = self.path.split("?")[0]
        reponses = {"/v1/models": modeles(), "/v1/limits": limites(),
                    "/v1/usage": {"data": []}}
        if chemin not in reponses:
            self.envoyer(404, "application/json", "{}")
            return
        self.envoyer(200, "application/json", json.dumps(reponses[chemin]))

    def do_POST(self):
        taille = int(self.headers.get("Content-Length", 0))
        corps = json.loads(self.rfile.read(taille) or "{}")
        if self.path != "/v1/chat/completions":
            self.envoyer(404, "application/json", "{}")
            return

        mot, message = choisir(corps)
        with open(sys.argv[2], "a", encoding="utf-8") as journal:
            journal.write(mot + "\n")
        fin = "tool_calls" if mot == "appel" else "stop"
        message = {"role": "assistant", **message}
        base = {"id": "chatcmpl-essai", "created": 1, "model": corps.get("model")}

        if not corps.get("stream"):
            choix = {"index": 0, "message": message, "finish_reason": fin}
            self.envoyer(200, "application/json", json.dumps(
                {**base, "object": "chat.completion", "choices": [choix],
                 "usage": USAGE}))
            return

        base["object"] = "chat.completion.chunk"
        morceaux = [
            {**base, "choices": [
                {"index": 0, "delta": message, "finish_reason": None}]},
            {**base, "choices": [
                {"index": 0, "delta": {}, "finish_reason": fin}]},
            {**base, "choices": [], "usage": USAGE},
        ]
        flux = "".join(f"data: {json.dumps(m)}\n\n" for m in morceaux)
        self.envoyer(200, "text/event-stream", flux + "data: [DONE]\n\n")


if __name__ == "__main__":
    ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1])), FauxAlbert).serve_forever()
