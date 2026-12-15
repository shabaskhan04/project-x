import Dashboard from "./dashboard";
export const dynamic = "force-dynamic";
export default function Page() {
  return (
    <Dashboard
      url={new URL(process.env.SUPABASE_URL!).origin}
      anon={process.env.SUPABASE_ANON_KEY!}
      owner={process.env.OWNER_ID!}
    />
  );
}
