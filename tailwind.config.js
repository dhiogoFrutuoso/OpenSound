/** @type {import('tailwindcss').Config} */
export default {
  content: ["./index.html", "./src/**/*.{js,ts,jsx,tsx}"],
  darkMode: "class",
  theme: {
    extend: {
      colors: {
        chassis: {
          950: "#0B0C0E",
          900: "#131519",
          850: "#171A20",
          800: "#1A1D23",
          700: "#242832",
          600: "#323846",
        },
        well: "#07080A",
        ink: {
          primary: "#E8ECF1",
          secondary: "#9BA3B4",
          muted: "#626B7D",
        },
        signal: {
          amber: "#F59E0B",
          blue: "#38BDF8",
          green: "#22C55E",
          yellow: "#EAB308",
          red: "#DC2626",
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
    },
  },
  plugins: [],
};
