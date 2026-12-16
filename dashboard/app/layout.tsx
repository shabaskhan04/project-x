import "./globals.css";

export const metadata = {
  title: "Project-X · Control room",
  description:
    "Private Project-X dashboard hosted on Vercel. The phone gateway serves the API.",
};

export default function Layout({ children }: { children: React.ReactNode }) {
  return (
    <html lang="en" className="dark">
      <body className="min-h-svh">{children}</body>
    </html>
  );
}
