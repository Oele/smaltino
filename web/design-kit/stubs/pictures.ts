// Stands in for src/pictures.ts in the design kit: the account's rules for pictures, as the
// app has them before the account says otherwise (everything shown), without the list of
// known rooms that the real one keeps.
import { createContext } from "react";
import type { PictureRules } from "../../src/core";

export const SHOW_EVERYTHING: PictureRules = { media: "always", invite_pictures: true };

export const PictureRulesContext = createContext<PictureRules>(SHOW_EVERYTHING);
