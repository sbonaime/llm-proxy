# Plan général

Ce fichier contient l'objectif du projet et le plan de travail réalisé ou à venir.  
Il est modifié à chaque étape du projet.

## Objectif

Ce projet vise à implémenter un proxy entre un client CLI et un serveur LLM.  
Initialement, l'objectif est que le proxy corrige à la volée les erreurs de syntaxe dans les réponses retournées par le serveur LLM sur le tool calling.    

En effet, certaines versions OSS de LLMs ou certaines APIs exposant ces LLMs peuvent renvoyer des réponses malformées au sens de la compatibilité OpenAI.  
Par exemple, les appels de fonctions peuvent se trouver dans le corps du message de réponse encadrés dans du XML au lieu d'être dans un objet JSON hors du message.  

Réflexion initiale sur la façon d'aborder l'architecture avec abstraction de Provider à base de Traits : 
https://gemini.google.com/share/eb2bb4076bc5


## Plan de travail
