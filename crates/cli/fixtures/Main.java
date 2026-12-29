package net.minecraft.client.main;

/**
 * Tiny stand-in for the Minecraft client used only by the deterministic smoke
 * test. The launcher starts it with the real generated command line, so the
 * smoke test exercises Java selection, classpath assembly, argument templating,
 * process supervision, log capture, playtime accounting and exit handling.
 */
public final class Main {
    private static String argValue(String[] args, String flag) {
        for (int i = 0; i + 1 < args.length; i++) {
            if (args[i].equals(flag)) {
                return args[i + 1];
            }
        }
        return null;
    }

    public static void main(String[] args) throws Exception {
        String username = argValue(args, "--username");
        String version = argValue(args, "--version");
        String assetIndex = argValue(args, "--assetIndex");
        String token = argValue(args, "--accessToken");
        String cp = System.getProperty("java.class.path", "");
        System.out.println("[12:00:00] [main/INFO] [fixture/FixtureMain]: Fixture Minecraft starting");
        System.out.println("[12:00:00] [main/INFO] [fixture/FixtureMain]: user=" + (username == null ? "<missing>" : username)
                + " version=" + (version == null ? "<missing>" : version)
                + " assetIndex=" + (assetIndex == null ? "<missing>" : assetIndex)
                + " tokenPresent=" + (token != null && !token.isEmpty())
                + " classpathEntries=" + (cp.isEmpty() ? 0 : cp.split(java.io.File.pathSeparator).length));
        System.out.println("[12:00:00] [Render thread/INFO] [minecraft/Minecraft]: Sound engine started");
        System.err.println("[12:00:00] [main/WARN] [fixture/FixtureMain]: Fixture warning on stderr");
        Thread.sleep(250);
        System.out.println("[12:00:01] [Render thread/INFO] [minecraft/Minecraft]: Stopping!");
        System.exit(0);
    }
}
