import "./style.css";
export const metadata = {
  title: "Project-X · Control room",
  description: "Private device dashboard",
};
export default function Layout({ children }: { children: React.ReactNode }) {
  return (
    <html lang="en">
      <body>
        <main>
          <header>◈　PROJECT-X　 /　 CONTROL ROOM</header>
          {children}
        </main>
      </body>
    </html>
  );
}
