# Logo llm-proxy

Rien de tout cela n'est encore branché : aucun fichier du dépôt ne référence
ces images. La marque n'est pas arrêtée.

## Dossiers

| Dossier | Contenu |
|---|---|
| `favicon/` | La favicon servie par les pages d'état et une variante aux couleurs du logo |
| `echange/` | Déclinaison de la piste 4, deux voies opposées |
| `oblique/` | Déclinaison de la piste 10, deux barres décalées -- écartée, trop proche du logo Albert |
| `pistes/` | Les esquisses, un sous-dossier par lot, avec la planche de comparaison |

Les lots dans l'ordre : `lot1-traits` cherche la parenté avec Albert,
`lot2-masses` change de vocabulaire, `lot3-rupture` coupe la parenté,
`lot4-principe` illustre ce que fait un proxy plutôt que sa position,
`lot5-cuivre` abandonne le bleu et le rouge pour une palette de métal,
`lot6-hexagone` reprend à plat une proposition d'utilisateur.

Chaque lot de `pistes/` porte une planche PNG : les candidats en grand, puis
à 48, 24 et 16 pixels, enfin sur fond sombre.

## Couleurs

| Rôle | Clair | Sombre |
|---|---|---|
| Requête | `#2845C1` | `#5A72EA` |
| Réponse | `#C83E49` | `#EE6F79` |
| Encre | `#10131A` | -- |

Les deux premières sont relevées au pixel sur `../albert-api.png`.

Le lot 5 sort de cette palette : `#C0703A` cuivre, `#E0A45C` laiton,
`#4E8C7A` patine, sur la même encre.

Le lot 6 aussi : `#5D68C4` indigo et `#1F9E8E` sarcelle sur fond clair,
`#6D77C7` et `#30AD9F` sur fond sombre. Relevées sur la proposition
d'origine puis foncées d'un cran pour tenir aussi sur blanc.

## Régénérer les PNG

    ./exporter.sh

Les SVG font foi, les PNG en sortent. Le script déduit la hauteur du
`viewBox`, un format non carré comme le bandeau n'est donc pas écrasé.
Il lui faut Chrome ou Chromium.
