/** Shared focus, hover and validation appearance for inputs and picker triggers. */
export const fieldAppearance =
    "w-full min-w-0 rounded-lg border border-primary-600 hover:border-primary-500 bg-surface-field px-3 py-2 text-base leading-6 text-primary-50 shadow-xs transition-colors placeholder:text-primary-400 disabled:cursor-not-allowed disabled:opacity-60 focus:border-accent-400 focus:ring-3 focus:ring-accent-400/20 focus:outline-none hover:enabled:not-aria-invalid:border-accent-400 aria-invalid:border-red-500 data-invalid:border-red-500 focus:aria-invalid:ring-red-500 motion-reduce:transition-none";

export const inputStyles = `min-h-form-control ${fieldAppearance}`;
