import { createContext } from "react";

import { version } from "../../../../../../package.json";

export const released = "https://github.com/rajohan/homelab/blob/v" + version + "/";
export const Manuals = createContext<ReadonlyMap<string, string>>(new Map());
