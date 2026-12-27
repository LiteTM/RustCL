package rustcl.bridge;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import dev.waterdog.waterdogpe.command.Command;
import dev.waterdog.waterdogpe.command.CommandSender;
import dev.waterdog.waterdogpe.command.CommandSettings;
import dev.waterdog.waterdogpe.event.defaults.InitialServerConnectedEvent;
import dev.waterdog.waterdogpe.event.defaults.PlayerDisconnectedEvent;
import dev.waterdog.waterdogpe.event.defaults.PlayerLoginEvent;
import dev.waterdog.waterdogpe.event.defaults.ServerConnectedEvent;
import dev.waterdog.waterdogpe.network.connection.handler.IJoinHandler;
import dev.waterdog.waterdogpe.network.connection.handler.IReconnectHandler;
import dev.waterdog.waterdogpe.network.connection.handler.ReconnectReason;
import dev.waterdog.waterdogpe.network.serverinfo.BedrockServerInfo;
import dev.waterdog.waterdogpe.network.serverinfo.ServerInfo;
import dev.waterdog.waterdogpe.player.ProxiedPlayer;
import dev.waterdog.waterdogpe.plugin.Plugin;
import dev.waterdog.waterdogpe.utils.types.TextContainer;

import java.io.IOException;
import java.lang.management.ManagementFactory;
import java.net.InetSocketAddress;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;
import java.util.function.Consumer;

public final class RustBridge extends Plugin implements IJoinHandler, IReconnectHandler {
    private static final String PREFIX = "§8[§6RustCL§8] §r";

    private Connection connection;
    private String name;
    private String template;
    private String cloudAddress;
    private long timeoutMillis;
    private volatile long lastPacket;
    private volatile boolean verified;
    private boolean stopping;

    private final Map<String, JsonObject> servers = new ConcurrentHashMap<>();
    private final Map<String, JsonObject> templates = new ConcurrentHashMap<>();
    private final Set<String> maintenance = ConcurrentHashMap.newKeySet();
    private final Set<String> notify = ConcurrentHashMap.newKeySet();
    private final Map<String, Boolean> modules = new ConcurrentHashMap<>();
    private final Map<String, Consumer<JsonArray>> callbacks = new ConcurrentHashMap<>();
    private final Map<String, String> lastServer = new ConcurrentHashMap<>();

    @Override
    public void onEnable() {
        Map<String, String> config = readConfig(Path.of("config.yml"));
        name = config.getOrDefault("server-name", "");
        if (name.isEmpty()) {
            getLogger().warn("server-name is missing in config.yml, this proxy was not started by RustCL.");
            return;
        }
        template = config.getOrDefault("template", "");
        cloudAddress = config.getOrDefault("cloud-address", "127.0.0.1");
        timeoutMillis = Math.max(5, parseInt(config.get("server-timeout"), 20)) * 1000L;
        try {
            connection = new Connection(cloudAddress, parseInt(config.get("cloud-port"), 3656), config.getOrDefault("auth-key", ""),
                    Boolean.parseBoolean(config.get("network-encryption")), parseInt(config.get("packet-size-limit"), 10485760),
                    (packet, fields) -> {
                        lastPacket = System.currentTimeMillis();
                        getProxy().getScheduler().scheduleTask(() -> handle(packet, fields), false);
                    },
                    () -> lost("Lost the connection to RustCL"));
        } catch (IOException e) {
            getLogger().error("Could not connect to RustCL at {}: {}", cloudAddress, e.getMessage());
            getProxy().shutdown();
            return;
        }
        lastPacket = System.currentTimeMillis();
        getProxy().setJoinHandler(this);
        getProxy().setReconnectHandler(this);
        getProxy().getEventManager().subscribe(PlayerLoginEvent.class, this::onLogin);
        getProxy().getEventManager().subscribe(PlayerDisconnectedEvent.class, e -> {
            lastServer.remove(e.getPlayer().getName());
            send("PlayerDisconnectPacket", e.getPlayer().getName());
        });
        getProxy().getEventManager().subscribe(InitialServerConnectedEvent.class, e -> switched(e.getPlayer(), e.getServerInfo()));
        getProxy().getEventManager().subscribe(ServerConnectedEvent.class, e -> switched(e.getPlayer(), e.getTargetServer()));
        getProxy().getCommandMap().registerCommand(new HubCommand());

        request("ServerHandshakeRequestPacket", f -> {
            if (!"VERIFIED".equals(f.get(0).getAsString())) {
                getLogger().error("RustCL denied the handshake, shutting down.");
                getProxy().shutdown();
                return;
            }
            verified = true;
            getLogger().info("Connected to RustCL as {}", name);
        }, name, ProcessHandle.current().pid(), getProxy().getConfiguration().getMaxPlayerCount());

        getProxy().getScheduler().scheduleRepeating(this::keepAlive, 20);
    }

    @Override
    public void onDisable() {
        stopping = true;
        if (connection != null) connection.close();
    }

    private void lost(String why) {
        if (stopping) return;
        stopping = true;
        getLogger().error("{}, shutting down.", why);
        getProxy().shutdown();
    }

    private void send(String packet, Object... payload) {
        if (connection != null) connection.send(packet, payload);
    }

    private void request(String packet, Consumer<JsonArray> then, Object... payload) {
        String id = UUID.randomUUID().toString().replace("-", "");
        callbacks.put(id, then);
        Object[] withId = java.util.Arrays.copyOf(payload, payload.length + 1);
        withId[payload.length] = id;
        send(packet, withId);
    }

    private void keepAlive() {
        if (System.currentTimeMillis() - lastPacket > timeoutMillis) {
            lost("RustCL stopped responding");
            return;
        }
        if (!verified) return;
        Runtime rt = Runtime.getRuntime();
        double cpu = ManagementFactory.getOperatingSystemMXBean() instanceof com.sun.management.OperatingSystemMXBean os
                ? Math.max(0, os.getProcessCpuLoad()) * 100 : 0;
        send("KeepAlivePacket", 20.0, 20.0, rt.totalMemory() - rt.freeMemory(), rt.totalMemory(), rt.maxMemory(), Math.round(cpu * 100) / 100.0);
    }

    private void handle(String packet, JsonArray f) {
        try {
            if (packet.endsWith("ResponsePacket")) {
                Consumer<JsonArray> then = callbacks.remove(f.remove(f.size() - 1).getAsString());
                if (then != null) then.accept(f);
                return;
            }
            switch (packet) {
                case "DisconnectPacket" -> {
                    getLogger().info("RustCL stopped this proxy ({})", str(f, 0));
                    stopping = true;
                    getProxy().shutdown();
                }
                case "BulkSyncPacket" -> {
                    replace(servers, f.get(0).getAsJsonArray());
                    replace(templates, f.get(1).getAsJsonArray());
                }
                case "ServerSyncPacket" -> sync(servers, f);
                case "TemplateSyncPacket" -> sync(templates, f);
                case "MaintenanceListSyncPacket" -> replace(maintenance, f.get(0).getAsJsonArray());
                case "NotificationListSyncPacket" -> replace(notify, f.get(0).getAsJsonArray());
                case "ModuleSyncPacket" -> f.get(0).getAsJsonObject().entrySet().forEach(e -> modules.put(e.getKey(), e.getValue().getAsBoolean()));
                case "ProxyRegisterServerPacket" -> {
                    String server = str(f, 0);
                    getProxy().removeServerInfo(server);
                    getProxy().registerServerInfo(new BedrockServerInfo(server, new InetSocketAddress(cloudAddress, f.get(1).getAsInt()), null));
                }
                case "ProxyUnregisterServerPacket" -> getProxy().removeServerInfo(str(f, 0));
                case "CloudNotificationPacket" -> {
                    String text = PREFIX + (f.size() > 2 ? str(f, 2) : str(f, 0));
                    for (ProxiedPlayer p : getProxy().getPlayers().values()) {
                        if (notify.contains(p.getName())) p.sendMessage(text);
                    }
                }
                case "PlayerKickPacket" -> {
                    ProxiedPlayer p = getProxy().getPlayer(str(f, 0));
                    if (p != null) p.disconnect(str(f, 2).isEmpty() ? str(f, 1) : str(f, 2));
                }
                case "PlayerTextPacket" -> {
                    ProxiedPlayer p = getProxy().getPlayer(str(f, 0));
                    if (p != null) sendText(p, str(f, 1), str(f, 2));
                }
                case "PlayerTransferPacket" -> {
                    ProxiedPlayer p = getProxy().getPlayer(str(f, 0));
                    ServerInfo target = getProxy().getServerInfo(str(f, 1));
                    if (p != null && target != null) p.connect(target);
                }
                case "CommandExecuteRequestPacket" -> {
                    CapturingSender sender = new CapturingSender();
                    getProxy().dispatchCommand(sender, str(f, 0));
                    JsonObject result = new JsonObject();
                    result.addProperty("id", str(f, 1));
                    result.addProperty("command_line", str(f, 0));
                    JsonArray lines = new JsonArray();
                    sender.lines.forEach(lines::add);
                    result.add("messages", lines);
                    send("CommandExecuteResponsePacket", result, str(f, 2));
                }
                default -> {
                }
            }
        } catch (RuntimeException e) {
            getLogger().error("Failed to handle {}", packet, e);
        }
    }

    private static void sendText(ProxiedPlayer p, String text, String type) {
        switch (type) {
            case "POPUP" -> p.sendPopup(text, "");
            case "TIP" -> p.sendTip(text);
            case "TITLE" -> p.sendTitle(text);
            case "ACTION_BAR" -> p.sendPopup(text, "");
            case "TOAST_NOTIFICATION" -> p.sendToastMessage("RustCL", text);
            default -> p.sendMessage(text);
        }
    }

    private void onLogin(PlayerLoginEvent e) {
        ProxiedPlayer p = e.getPlayer();
        JsonObject tpl = templates.get(template);
        if (tpl != null && tpl.get("maintenance").getAsBoolean() && !maintenance.contains(p.getName())) {
            e.setCancelReason("§cThis network is in maintenance.");
            e.setCancelled(true);
            return;
        }
        JsonObject player = new JsonObject();
        player.addProperty("name", p.getName());
        player.addProperty("address", p.getAddress().getHostString() + ":" + p.getAddress().getPort());
        player.addProperty("xboxUserId", p.getXuid());
        player.addProperty("uniqueId", p.getUniqueId().toString());
        player.addProperty("currentProxy", name);
        send("PlayerConnectPacket", player);
    }

    private void switched(ProxiedPlayer p, ServerInfo server) {
        if (server == null || server.getServerName().equals(lastServer.put(p.getName(), server.getServerName()))) return;
        send("PlayerSwitchServerPacket", p.getName(), server.getServerName());
    }

    /** Online, non-maintenance lobby server with the fewest players, skipping {@code except}. */
    private ServerInfo lobby(ServerInfo except) {
        List<ServerInfo> candidates = new ArrayList<>();
        for (JsonObject s : servers.values()) {
            JsonObject tpl = templates.get(s.get("template").getAsString());
            if (tpl == null || !tpl.get("lobby").getAsBoolean() || tpl.get("maintenance").getAsBoolean()) continue;
            if (!"ONLINE".equals(s.get("serverStatus").getAsString())) continue;
            ServerInfo info = getProxy().getServerInfo(s.get("name").getAsString());
            if (info != null && info != except) candidates.add(info);
        }
        return candidates.stream().min(Comparator.comparingInt(i -> i.getPlayers().size())).orElse(null);
    }

    @Override
    public ServerInfo determineServer(ProxiedPlayer player) {
        return lobby(null);
    }

    @Override
    public ServerInfo getFallbackServer(ProxiedPlayer player, ServerInfo oldServer, ReconnectReason reason, String kickMessage) {
        return lobby(oldServer);
    }

    private final class HubCommand extends Command {
        HubCommand() {
            super("hub", CommandSettings.builder().setDescription("Go back to a lobby").setAliases("lobby").build());
        }

        @Override
        public boolean onExecute(CommandSender sender, String alias, String[] args) {
            if (!(sender instanceof ProxiedPlayer p)) {
                sender.sendMessage("Only players can use this command.");
                return true;
            }
            if (!modules.getOrDefault("hub_command_module", false)) {
                p.sendMessage(PREFIX + "§cThe hub command is disabled.");
                return true;
            }
            JsonObject current = p.getServerInfo() == null ? null : servers.get(p.getServerInfo().getServerName());
            JsonObject tpl = current == null ? null : templates.get(current.get("template").getAsString());
            if (tpl != null && tpl.get("lobby").getAsBoolean()) {
                p.sendMessage(PREFIX + "§cYou are already on a lobby.");
                return true;
            }
            ServerInfo target = lobby(p.getServerInfo());
            if (target == null) p.sendMessage(PREFIX + "§cNo lobby is online right now.");
            else p.connect(target);
            return true;
        }
    }

    private final class CapturingSender implements CommandSender {
        final List<String> lines = new ArrayList<>();

        @Override public String getName() { return "RustCL"; }
        @Override public boolean isPlayer() { return false; }
        @Override public boolean hasPermission(String permission) { return true; }
        @Override public void sendMessage(String message) { lines.add(message.replaceAll("§.", "")); }
        @Override public void sendMessage(TextContainer message) { sendMessage(getProxy().translate(message)); }
        @Override public dev.waterdog.waterdogpe.ProxyServer getProxy() { return RustBridge.this.getProxy(); }
    }

    private static void sync(Map<String, JsonObject> into, JsonArray f) {
        JsonObject entry = f.get(0).getAsJsonObject();
        String key = entry.get("name").getAsString();
        if (f.size() > 1 && f.get(1).getAsBoolean()) into.remove(key);
        else into.put(key, entry);
    }

    private static void replace(Map<String, JsonObject> into, JsonArray list) {
        Map<String, JsonObject> fresh = new HashMap<>();
        for (JsonElement e : list) fresh.put(e.getAsJsonObject().get("name").getAsString(), e.getAsJsonObject());
        into.keySet().retainAll(fresh.keySet());
        into.putAll(fresh);
    }

    private static void replace(Set<String> into, JsonArray list) {
        Set<String> fresh = new java.util.HashSet<>();
        for (JsonElement e : list) fresh.add(e.getAsString());
        into.retainAll(fresh);
        into.addAll(fresh);
    }

    private static String str(JsonArray f, int i) {
        return i < f.size() && !f.get(i).isJsonNull() ? f.get(i).getAsString() : "";
    }

    private static int parseInt(String value, int fallback) {
        try {
            return Integer.parseInt(value == null ? "" : value.trim());
        } catch (NumberFormatException e) {
            return fallback;
        }
    }

    /** Top-level {@code key: value} lines of WaterdogPE's config.yml, where RustCL writes the cloud settings. */
    private static Map<String, String> readConfig(Path file) {
        Map<String, String> out = new HashMap<>();
        try {
            for (String line : Files.readAllLines(file)) {
                int colon = line.indexOf(':');
                if (colon <= 0 || Character.isWhitespace(line.charAt(0)) || line.startsWith("#")) continue;
                out.put(line.substring(0, colon).trim(), line.substring(colon + 1).trim().replaceAll("^\"|\"$", ""));
            }
        } catch (IOException ignored) {
        }
        return out;
    }
}
