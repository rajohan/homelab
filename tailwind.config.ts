import typography from "@tailwindcss/typography";
import type { Config } from "tailwindcss";

export default {
    theme: {
        extend: {
            keyframes: {
                "loading-state-second-dot": {
                    "0%, 32%": { opacity: "0" },
                    "33%, 100%": { opacity: "1" },
                },
                "loading-state-third-dot": {
                    "0%, 65%": { opacity: "0" },
                    "66%, 100%": { opacity: "1" },
                },
            },
        },
    },
    plugins: [typography],
} satisfies Config;
