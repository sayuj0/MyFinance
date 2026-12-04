export const DEFAULT_MODEL = "gpt-6-luna";

export type Model = { slug: string; display_name: string };
export type Connection = { signedIn: boolean; planEnabled: boolean };

export const modelPresets: readonly Model[] = [
  { slug: DEFAULT_MODEL, display_name: "GPT-6 Luna" },
  { slug: "gpt-6.2-sol", display_name: "GPT-6.2 Sol" },
  { slug: "gpt-6.2-astra", display_name: "GPT-6.2 Astra" },
];

export function modelName(slug: string, catalog: readonly Model[] = []) {
  return catalog.find((model) => model.slug === slug)?.display_name ??
    modelPresets.find((model) => model.slug === slug)?.display_name ?? slug;
}

export type Preferences = {
  preferredModel: string;
  compactNavigation: boolean;
  privacyMode: boolean;
};

export type WorkspaceStatus = {
  schemaVersion: number;
  preferences: Preferences;
};

export type PreferenceChange =
  | { kind: "preferredModel"; value: string }
  | { kind: "compactNavigation"; value: boolean }
  | { kind: "privacyMode"; value: boolean };

export type RestoreResult = {
  workspace: WorkspaceStatus;
  safetyCopyName: string;
};

export const displayError = (error: unknown) =>
  typeof error === "string" ? error : "MyFinance could not complete the operation.";
