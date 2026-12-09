// SPDX-License-Identifier: GPL-3.0-only
package org.asamk.signal.manager.helper;

import org.asamk.signal.manager.api.MessageEnvelope;
import org.asamk.signal.manager.api.ReceiveConfig;
import org.asamk.signal.manager.storage.recipients.RecipientResolver;
import org.asamk.signal.util.Util;
import org.whispersystems.signalservice.api.messages.SignalServiceAttachmentPointer;
import org.whispersystems.signalservice.api.messages.SignalServiceAttachmentRemoteId;
import org.whispersystems.signalservice.api.messages.SignalServiceDataMessage;

import java.awt.image.BufferedImage;
import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.attribute.PosixFilePermissions;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import javax.imageio.ImageIO;

public final class ImageCacheProbe {
    private static final String ACI = "11111111-1111-4111-8111-111111111111";
    private static final int MIB = 1024 * 1024;

    public static void main(String[] args) throws Exception {
        var root = Files.createTempDirectory("sgi-probe-");
        var cache = root.resolve("received-images-" + ACI);
        var png = encode("png", 32, 24);
        var p = pointer(1, "image/png", png.length, 1);
        var samePointer = pointer(1, "image/png", png.length, 1);
        check(p != samePointer, "pointer identity control");
        check(!new ReceiveConfig(false, false, false, false, false).receiveImagesOnly(), "default off");
        check(new ReceiveConfig(false, false, false, false, false, true).ignoreAttachments(), "no bulk receive");
        check(SgiImageCache.eligible(message(p).build()).isPresent(), "ordinary image eligible");
        check(SgiImageCache.eligible(message(p).withViewOnce(true).build()).isEmpty(), "view once");
        check(SgiImageCache.eligible(message(p).withExpiration(5).build()).isEmpty(), "expiring");
        check(SgiImageCache.eligible(message(p).asExpirationUpdate().build()).isEmpty(), "timer update");
        check(SgiImageCache.eligible(message(p, samePointer).build()).isEmpty(), "multiple attachments");
        check(SgiImageCache.eligible(message(pointer(1, "image/gif", png.length, 1)).build()).isEmpty(), "GIF");
        check(SgiImageCache.eligible(message(pointer(1, "image/png", 8 * MIB + 1, 1)).build()).isEmpty(), "size");
        check(SgiImageCache.eligible(message(pointer(1, "image/png", 0, 1)).build()).isEmpty(), "unknown size");

        var handle = SgiImageCache.cache(cache, p, (staging, limit) -> {
            check(limit == 9 * MIB, "bounded transfer request");
            return new ByteArrayInputStream(png);
        });
        check(handle.matches("v1-[0-9a-f]{64}"), "opaque handle");
        check(Files.mismatch(cache.resolve(handle), Files.write(root.resolve("expected"), png)) == -1, "cached PNG");
        check(perms(cache).equals("rwx------") && perms(cache.resolve(handle)).equals("rw-------"), "private modes");
        var replacement = SgiImageCache.cache(cache, samePointer, (staging, limit) -> {
            Files.delete(cache.resolve(handle));
            return new ByteArrayInputStream(png);
        });
        check(!replacement.equals(handle) && Files.exists(cache.resolve(replacement)),
                "purging a publication during download cannot remove the replacement");

        var jpeg = encode("jpeg", 24, 32);
        var jpegHandle = SgiImageCache.cache(cache, pointer(2, "image/jpeg", jpeg.length, 1),
                (staging, limit) -> new ByteArrayInputStream(jpeg));
        check(!jpegHandle.equals(handle), "distinct JPEG");
        fails(() -> SgiImageCache.cache(cache, pointer(3, "image/jpeg", png.length, 1),
                (staging, limit) -> new ByteArrayInputStream(png)), "wrong format");
        var corrupt = new byte[16];
        fails(() -> SgiImageCache.cache(cache, pointer(3, "image/png", corrupt.length, 1),
                (staging, limit) -> new ByteArrayInputStream(corrupt)), "corrupt header");
        var wide = encode("png", 8193, 1);
        fails(() -> SgiImageCache.cache(cache, pointer(3, "image/png", wide.length, 1),
                (staging, limit) -> new ByteArrayInputStream(wide)), "oversize dimensions");
        fails(() -> SgiImageCache.cache(cache, pointer(3, "image/png", png.length - 1, 1),
                (staging, limit) -> new ByteArrayInputStream(png)), "excess plaintext");
        fails(() -> SgiImageCache.cache(cache, pointer(3, "image/png", png.length, 1),
                (staging, limit) -> { throw new IOException("synthetic transfer failure"); }), "failed transfer");
        try (var files = Files.list(cache)) {
            check(files.count() == 2, "failed transfers leave no cache files");
        }
        var link = root.resolve("link");
        Files.createSymbolicLink(link, cache);
        fails(() -> SgiImageCache.cache(link, p, ImageCacheProbe::unexpectedDownload), "symlink directory");
        var saturated = Files.createDirectory(root.resolve("saturated"), PosixFilePermissions.asFileAttribute(
                PosixFilePermissions.fromString("rwx------")));
        var mode = PosixFilePermissions.asFileAttribute(PosixFilePermissions.fromString("rw-------"));
        var oldest = saturated.resolve("%064x".formatted(0));
        for (int i = 0; i < 8; i++) {
            var file = Files.createFile(saturated.resolve("%064x".formatted(i)), mode);
            try (var sparse = new java.io.RandomAccessFile(file.toFile(), "rw")) {
                sparse.setLength(8L * MIB);
            }
            Files.setLastModifiedTime(file, java.nio.file.attribute.FileTime.fromMillis(1000L + i));
        }
        var residue = Files.createFile(saturated.resolve(".sgi-cipher-123"), mode);
        fails(() -> SgiImageCache.cache(saturated, pointer(3, "image/png", png.length, 1),
                (staging, limit) -> new ByteArrayInputStream(new byte[png.length])), "bad data at quota");
        check(Files.exists(oldest), "bad payload did not evict a file");
        check(!Files.exists(residue), "interrupted staging removed");
        var fresh = SgiImageCache.cache(saturated, pointer(3, "image/png", png.length, 1),
                (staging, limit) -> new ByteArrayInputStream(png));
        check(!Files.exists(oldest) && Files.exists(saturated.resolve(fresh)), "evicts oldest at quota");
        try (var files = Files.list(saturated)) {
            check(files.count() == 8, "only the oldest image was evicted");
        }

        var fingerprint = SgiImageCache.key(p).orElseThrow();
        checkWire(samePointer, fingerprint, replacement, true, true);
        checkWire(pointer(1, "image/png", png.length, 2), fingerprint, replacement, true, false);
        checkWire(pointer(3, "image/png", png.length, 1), fingerprint, replacement, true, false);
        checkWire(samePointer, fingerprint, replacement, false, false);
        System.out.println("Image cache and JSON wire probe passed");
    }

    private static void checkWire(SignalServiceAttachmentPointer pointer, String fingerprint, String handle,
            boolean allow, boolean ready)
            throws Exception {
        var fileProvider = new MessageEnvelope.AttachmentFileProvider() {
            @Override
            public File getFile(SignalServiceAttachmentPointer ignored) { return new File("stock-id.png"); }

            @Override
            public Optional<String> getSgiCacheHandle(SignalServiceAttachmentPointer mapped) {
                return SgiImageCache.key(mapped).filter(fingerprint::equals).map(ignored -> handle);
            }
        };
        var mapper = MessageEnvelope.Data.class.getDeclaredMethod("from", SignalServiceDataMessage.class,
                Map.class, RecipientResolver.class, RecipientAddressResolver.class,
                MessageEnvelope.AttachmentFileProvider.class, boolean.class);
        mapper.setAccessible(true);
        var data = (MessageEnvelope.Data) mapper.invoke(null, message(pointer).build(), Map.of(),
                null, null, fileProvider, allow);
        var jsonMapper = Class.forName("org.asamk.signal.json.JsonAttachment")
                .getDeclaredMethod("from", MessageEnvelope.Data.Attachment.class);
        jsonMapper.setAccessible(true);
        var json = Util.createJsonObjectMapper().valueToTree(jsonMapper.invoke(null, data.attachments().getFirst()));
        check(json.path("id").asText().equals("stock-id.png"), "stock attachment ID unchanged");
        if (ready) {
            check(json.path("sgiCacheHandle").asText().equals(handle), "wire cache handle");
        } else {
            check(!json.has("sgiCacheHandle"), "no unready/ineligible wire handle");
        }
    }

    private static SignalServiceDataMessage.Builder message(SignalServiceAttachmentPointer... pointers) {
        return SignalServiceDataMessage.newBuilder().withTimestamp(1L).withAttachments(List.of(pointers));
    }

    private static SignalServiceAttachmentPointer pointer(long id, String mime, int size, int digestMarker) {
        var digest = new byte[32];
        digest[0] = (byte) digestMarker;
        return new SignalServiceAttachmentPointer(0, new SignalServiceAttachmentRemoteId.V2(id), mime, new byte[64],
                Optional.of(size), Optional.empty(), 0, 0, Optional.of(digest), Optional.empty(), 0, Optional.empty(),
                false, false, false, Optional.empty(), Optional.empty(), 0L, null);
    }

    private static byte[] encode(String format, int width, int height) throws IOException {
        var out = new ByteArrayOutputStream();
        check(ImageIO.write(new BufferedImage(width, height, BufferedImage.TYPE_INT_RGB), format, out), "fixture encoder");
        return out.toByteArray();
    }

    private static String perms(Path path) throws IOException {
        return PosixFilePermissions.toString(Files.getPosixFilePermissions(path));
    }

    private static ByteArrayInputStream unexpectedDownload(Path staged, long limit) {
        throw new AssertionError("unexpected transfer");
    }

    private static void check(boolean condition, String label) {
        if (!condition) throw new AssertionError(label);
    }

    private static void fails(IoRunnable run, String label) throws IOException {
        try {
            run.run();
        } catch (IOException expected) {
            return;
        }
        throw new AssertionError(label);
    }

    @FunctionalInterface
    private interface IoRunnable { void run() throws IOException; }
}
