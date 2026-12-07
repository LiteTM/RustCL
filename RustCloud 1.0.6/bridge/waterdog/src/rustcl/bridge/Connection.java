package rustcl.bridge;

import com.google.gson.Gson;
import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonParser;

import java.io.ByteArrayOutputStream;
import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import java.net.InetSocketAddress;
import java.net.Socket;
import java.nio.charset.StandardCharsets;
import java.util.function.BiConsumer;
import java.util.zip.DataFormatException;
import java.util.zip.Deflater;
import java.util.zip.Inflater;

/**
 * TCP link to RustCL. Frame: 4-byte big-endian length + JSON array [name, time, ...payload, authKey],
 * zlib-compressed when enabled. Packets are read on a daemon thread and handed to {@code onPacket}.
 */
final class Connection {
    private static final Gson GSON = new Gson();

    private final Socket socket = new Socket();
    private final DataOutputStream out;
    private final String key;
    private final boolean compress;

    Connection(String address, int port, String key, boolean compress, int limit,
               BiConsumer<String, JsonArray> onPacket, Runnable onClose) throws IOException {
        this.key = key;
        this.compress = compress;
        socket.connect(new InetSocketAddress(address, port), 5000);
        socket.setTcpNoDelay(true);
        out = new DataOutputStream(socket.getOutputStream());
        DataInputStream in = new DataInputStream(socket.getInputStream());
        Thread reader = new Thread(() -> {
            try {
                while (true) {
                    int length = in.readInt();
                    if (length < 0 || length > limit) break;
                    byte[] body = new byte[length];
                    in.readFully(body);
                    JsonArray data = JsonParser.parseString(new String(compress ? inflate(body) : body, StandardCharsets.UTF_8)).getAsJsonArray();
                    if (data.size() < 3 || !key.equals(data.remove(data.size() - 1).getAsString())) continue;
                    String name = data.get(0).getAsString();
                    JsonArray fields = new JsonArray();
                    for (int i = 2; i < data.size(); i++) fields.add(data.get(i));
                    onPacket.accept(name, fields);
                }
            } catch (Exception ignored) {
                // closed or garbage: either way the link is gone
            }
            close();
            onClose.run();
        }, "RustBridge-Reader");
        reader.setDaemon(true);
        reader.start();
    }

    synchronized void send(String name, Object... payload) {
        JsonArray data = new JsonArray();
        data.add(name);
        data.add(System.currentTimeMillis() / 1000.0);
        for (Object o : payload) data.add(o instanceof JsonElement e ? e : GSON.toJsonTree(o));
        data.add(key);
        byte[] body = data.toString().getBytes(StandardCharsets.UTF_8);
        if (compress) body = deflate(body);
        try {
            out.writeInt(body.length);
            out.write(body);
            out.flush();
        } catch (IOException e) {
            close();
        }
    }

    void close() {
        try {
            socket.close();
        } catch (IOException ignored) {
        }
    }

    private static byte[] deflate(byte[] data) {
        Deflater deflater = new Deflater(3);
        deflater.setInput(data);
        deflater.finish();
        ByteArrayOutputStream buf = new ByteArrayOutputStream(data.length / 2 + 16);
        byte[] chunk = new byte[8192];
        while (!deflater.finished()) buf.write(chunk, 0, deflater.deflate(chunk));
        deflater.end();
        return buf.toByteArray();
    }

    private static byte[] inflate(byte[] data) throws DataFormatException {
        Inflater inflater = new Inflater();
        inflater.setInput(data);
        ByteArrayOutputStream buf = new ByteArrayOutputStream(data.length * 4);
        byte[] chunk = new byte[8192];
        while (!inflater.finished()) {
            int n = inflater.inflate(chunk);
            if (n == 0 && (inflater.needsInput() || inflater.needsDictionary())) break;
            buf.write(chunk, 0, n);
        }
        inflater.end();
        return buf.toByteArray();
    }
}
