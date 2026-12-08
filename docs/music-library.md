# Music library

Songs live in `<project>/audio/`, which can be a plain folder or a mount of
your whole music collection, subfolders included:

```
audio/
  Bing Crosby/White Christmas (1947)/01 White Christmas.flac
  Mariah Carey/Merry Christmas/02 All I Want for Christmas Is You.mp3
  Carol of the Bells.mp3
```

* A sequence refers to its song by the path relative to `audio/`. Paths may
  contain ordinary song-title characters (spaces, apostrophes, parentheses,
  `&`, accents), but never `..`, absolute paths, hidden (`.`-prefixed)
  folders, or symlinks that lead outside the folder.
* Playable types: mp3, flac, m4a/aac, ogg/oga/opus, wav, aiff, wma.
* Marquee only reads this folder, so mounting it **read-only** is
  recommended. Analysis results go to `<project>/analysis/`.

## Picking songs

You never type paths. **Sequences → Generate from a song** and the
sequence editor's **Choose a song** both open a search box over the whole
library: type any words from the artist, album or title. The listing is
cached for 10 minutes; press **Rescan** after adding files. The API is
`GET /api/audio?q=<words>&limit=50&refresh=true`.

## Mounting a NAS share (NFS)

On the NAS, export the music share read-only to the Marquee host. Then, on
the host:

```bash
sudo apt install -y nfs-common
showmount -e <NAS IP>
echo '<NAS IP>:/Music  /var/lib/marquee/project/audio  nfs  ro,_netdev,nofail,x-systemd.automount,x-systemd.mount-timeout=30  0 0' | sudo tee -a /etc/fstab
sudo systemctl daemon-reload && sudo mount -a
sudo -u marquee ls /var/lib/marquee/project/audio | head
```

If the last command says "Permission denied", set the NFS export to squash
all users (or make the files world-readable). Add
`RequiresMountsFor=/var/lib/marquee/project/audio` to the Marquee service so
it starts after the mount.

Large libraries take a moment to list over NFS the first time; searches after
that use the cached listing.
