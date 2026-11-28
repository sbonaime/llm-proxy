# whisper.el (Emacs)

> [!NOTE]
> Ce guide ne remplace pas la documentation officielle du client. Il décrit
> une configuration testée à une date donnée et peut être obsolète quand vous
> le lisez.

[whisper.el](https://github.com/natrys/whisper.el) transcrit la voix dans
Emacs. En mode `openai`, il envoie l'enregistrement sur
`/v1/audio/transcriptions`, que le proxy relaie vers Albert. Configuration
proposée par csantosb (#103), requêtes rejouées par curl le 25 novembre 2026.

Dans `init.el` :
```elisp
(setq whisper-server-mode 'openai
      whisper-openai-api-baseurl "http://127.0.0.1:8080/"
      whisper-openai-api-key "llm-proxy"
      whisper-openai-model "whisper-large-v3"
      whisper-language "fr"
      whisper-translate nil)
```

whisper.el refuse de partir sans clé : mettez n'importe quel texte non vide
ou le jeton `PROXY_API_KEY` si le proxy en porte un.

D'après la documentation d'Albert, `whisper-language` donne la langue du
texte rendu : si elle diffère de celle de l'enregistrement, Albert traduit.
Dans les essais de #103, cette traduction reste incertaine : l'espagnol vers
le français traduit presque toujours, le français vers l'anglais reste en
français. Pour une transcription fiable, mettez la langue de
l'enregistrement. Albert refuse `auto` (422) et whisper.el envoie
toujours ce champ, la détection automatique n'est donc pas possible.

Laissez `whisper-translate` à `nil`. Avec `t`, whisper.el appelle
`/v1/audio/translations`, qu'Albert ne sert pas (404).
