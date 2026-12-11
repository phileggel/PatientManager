import "i18next";

// i18next 27 turns strictInterpolationChecks on by default. The resources are not
// typed here (keys are plain strings), so the check proves nothing about a key's
// variables and only refuses an optional `params` passed through: the pre-27
// behaviour is kept. Remove this once the resources are typed.
declare module "i18next" {
  interface CustomTypeOptions {
    strictInterpolationChecks: false;
  }
}
