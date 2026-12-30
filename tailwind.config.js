/** @type {import('tailwindcss').Config} */
export default {
  content: ["./index.html", "./src/**/*.{js,ts,jsx,tsx}"],
  darkMode: "class",
  theme: {
    extend: {
      colors: {
        studio: {
          950: "#090a0e",
          900: "#0f1117",
          850: "#141720",
          800: "#1a1e29",
          700: "#242a38",
          600: "#323a4d",
        },
      },
      fontFamily: {
        sans: [
          "Inter",
          "Segoe UI",
          "system-ui",
          "-apple-system",
          "sans-serif",
        ],
        mono: ["JetBrains Mono", "Cascadia Code", "Consolas", "monospace"],
      },
      boxShadow: {
        "pad-active": "0 0 24px -4px var(--pad-glow, rgba(99, 102, 241, 0.55))",
      },
    },
  },
  plugins: [],
};
