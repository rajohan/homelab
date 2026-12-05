import { httpOperations } from "./generated/http";

/** Shared password length boundaries for enrollment, sign-in and security proofs. */
export const passwordPolicy = httpOperations.authLogin.passwordPolicy;
