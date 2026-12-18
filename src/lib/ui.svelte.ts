// Which page is shown, shared so any page can send the user to another one.
export type Page = "batch" | "folder" | "external" | "extract" | "queue" | "logs" | "settings";

export const ui = $state({ page: "batch" as Page });
