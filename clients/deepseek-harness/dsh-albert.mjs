#!/usr/bin/env node
/*
 * dsh-albert.mjs
 * Lance DeepSeek Harness branché sur llm-proxy, avec les modèles Albert lus
 * sur GET /v1/models. dsh ne sait pas les découvrir seul.
 *
 * Usage : node dsh-albert.mjs [web | --profile headless "tâche"]
 * Sans argument, lance l'interface web.
 *
 * Auteur : O. Booklage
 * Date : Septembre 2026
 * Licence : CC BY-SA 4.0
 */

import { spawn } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";

const URL_PROXY = process.env.LLM_PROXY_URL ?? "http://127.0.0.1:8080";
const JETON = process.env.PROXY_API_KEY ?? "llm-proxy";

/* Albert n'annonce pas la limite de sortie. Même valeur que le greffon OpenCode. */
const SORTIE_MAX = 32768;

const TYPES_CONVERSATION = ["text-generation", "image-text-to-text"];

/* Le prompt de dsh pèse 8 000 jetons avant le premier message. */
const FENETRE_MIN = 32768;

/* Refuse les outils (400) et sa fenêtre ne l'écarte plus. */
const SANS_OUTILS = ["openweight-ocr"];

/* dsh 0.1.5 exige import.meta.main (Node 24.2) et sort muet sans lui. */
const [majeur, mineur] = process.versions.node.split(".").map(Number);
if (majeur < 24 || (majeur === 24 && mineur < 2)) {
  console.error(`[dsh-albert] Node ${process.versions.node} : dsh demande Node 24.2 ou plus.`);
  process.exit(1);
}

async function lireModeles() {
  try {
    const reponse = await fetch(`${URL_PROXY}/v1/models`, {
      headers: { Authorization: `Bearer ${JETON}` },
      signal: AbortSignal.timeout(5000),
    });
    if (!reponse.ok) {
      throw new Error(`HTTP ${reponse.status}`);
    }
    const corps = await reponse.json();
    return Array.isArray(corps.data) ? corps.data : [];
  } catch (erreur) {
    console.error(`[dsh-albert] ${URL_PROXY}/v1/models injoignable : ${erreur.message}`);
    return [];
  }
}

/* Une entrée de /v1/models vers un modèle du catalogue dsh. */
function versModeleDsh(entree) {
  const identifiant = entree.id ?? "";
  /* L'id porte le préfixe de Claude Code ; l'alias court est celui qui le termine. */
  const alias = entree.aliases?.find((candidat) => identifiant.endsWith(candidat)) ?? identifiant;
  return entree.max_context_length
    ? { id: alias, contextWindow: entree.max_context_length }
    : { id: alias };
}

/* Les champs absents ne font rien écarter : le proxy les omet quand il sert son dernier état connu. */
function convientADsh(entree) {
  const converse = !entree.model_type || TYPES_CONVERSATION.includes(entree.model_type);
  const assezGrand = !entree.max_context_length || entree.max_context_length >= FENETRE_MIN;
  const outils = !(entree.aliases ?? [entree.id]).some((nom) => SANS_OUTILS.includes(nom));
  return converse && assezGrand && outils;
}

const modeles = (await lireModeles()).filter(convientADsh).map(versModeleDsh);

if (modeles.length === 0) {
  console.error("[dsh-albert] aucun modèle de conversation annoncé, lancement annulé.");
  process.exit(1);
}

/* JSON est du YAML valide : dsh lit ce patch comme un fichier --patch ordinaire.
   Albert passe par une route pi-ai à part : la route DeepSeek officielle garde
   ses modèles et son adresse. */
const patch = [
  { id: "agent-default-model", config: { provider: "albert", model: modeles[0].id } },
  {
    id: "llm-pi-ai",
    config: {
      providers: {
        albert: {
          displayName: "Albert (llm-proxy)",
          apiKeyEnv: "LLM_PROXY_API_KEY",
          api: "openai-completions",
          baseURL: `${URL_PROXY}/v1`,
          defaultContextWindow: FENETRE_MIN,
          defaultMaxTokens: SORTIE_MAX,
          models: modeles,
        },
      },
    },
  },
];

const dossier = process.env.DSH_HOME ?? join(homedir(), ".dsh");
const fichier = join(dossier, "llm-proxy.patch.json");
mkdirSync(dossier, { recursive: true });
writeFileSync(fichier, JSON.stringify(patch, null, 2));

/* --patch se place après "web", mais avant les arguments de l'application pour --profile. */
const args = process.argv.slice(2);
const argsDsh =
  args.length === 0 || args[0] === "web"
    ? ["web", "--patch", fichier, ...args.slice(1)]
    : ["--patch", fichier, ...args];

console.error(`[dsh-albert] ${modeles.length} modèle(s), défaut ${modeles[0].id}, patch ${fichier}`);

const enfant = spawn("npx", ["-y", "@deepseek-ai/dsh", ...argsDsh], {
  stdio: "inherit",
  env: { ...process.env, LLM_PROXY_API_KEY: JETON },
  shell: process.platform === "win32",
});
enfant.on("exit", (code) => process.exit(code ?? 1));
