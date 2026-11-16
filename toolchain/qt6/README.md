# SDK Qt 6 de Kobo

Copié de [Nickelite](https://github.com/open-source-arena/Nickelite/tree/dd70ef1a9b3ae416d31e5dd6c80c18c2bf6afd41/toolchain/qt6), révision `dd70ef1a9b3ae416d31e5dd6c80c18c2bf6afd41`. `LICENSE.nickelite` conserve sa licence ; `source/NOTICE` et `source/LICENSES/` accompagnent les patches de Qt. `source/source.json` épingle les sources Qt 6.5.2 et Kobo, avec leurs empreintes SHA-256. Le backend VNC vient de `docs/emulator/rebuild-vnc.sh` de cette même révision.

Ce SDK cible ARMv7 hard-float/NEON, glibc 2.35 et le Qt **Kobo 6.5.2** des firmwares **5.18.270971** et **6.0.279225**. Il ne remplace pas NickelTC/Qt 5.2.1 pour le firmware 4. Les en-têtes d'un Qt 6 natif de bureau ne valident pas l'ABI de Kobo.

## Construire

Depuis la racine du dépôt :

```sh
git submodule update --init --recursive
docker build --target bookwise -t bookwise-nickeltc-qt6 \
  -f toolchain/qt6/Dockerfile toolchain/qt6
docker run --rm -v "$PWD:$PWD" -w "$PWD" -u "$(id -u):$(id -g)" \
  -e HOME=/tmp bookwise-nickeltc-qt6 mise run build::package::qt6
```

Les tâches hôtes équivalentes sont `mise run toolchain::qt6`, puis `mise run build::qt6`. L'étape Docker `toolchain` contient seulement le SDK ; `bookwise` y ajoute Rust 1.99.1, mise et resvg. Le `check.sh` du SDK compile du C ARM, du C++ via pkg-config et qmake, puis un plugin via CMake/moc et les en-têtes privés Qt.

`hook/NickelHookQt6` est un sous-module distinct, épinglé à `240014344a830020020ae47fc7f1795aa637f92d` comme dans Nickelite ; il gère Qt 6 et les pages GOT protégées. `hook/NickelHook` garde son ancienne révision pour Qt 5. `NH_QT_MAJOR=6` sélectionne le nouveau fork et C++17 ; la valeur par défaut reste 5. Les tâches mise nettoient les objets et fichiers moc/rcc avant chaque compilation du hook pour ne pas mélanger les ABI. Avec `make` directement, faire également `make NH_QT_MAJOR=6 clean` avant de changer de Qt, de toolchain ou de version. Ne pas lancer les deux variantes du hook simultanément dans le même checkout.

La CLI Qt 6 est compilée dans `cli/target/qt6/`, avec le préfixe `arm-kobo-linux-gnueabihf-` explicite plutôt que celui de `cli/.cargo/config.toml`. Le hook compilé est aussi conservé dans `hook/libhardcover-qt6.so`. Le chemin de compilation firmware 4 reste `mise run build::package` dans NickelTC et produit `KoboRoot.tgz`.

## Contrat des paquets

`scripts/package qt5` crée `KoboRoot.tgz` avec les trois fichiers habituels, relatifs à `/`. `scripts/package qt6` crée :

- `Kobo.tgz`, contenant seulement `imageformats/libhardcover.so`, relatif à **`/usr/local/Kobo`** et non à `/` ;
- `BookwiseNickel-qt6.zip`, contenant `.kobo/Kobo.tgz`, `.adds/NickelHardcover/cli`, `.adds/NickelHardcover/config_example.ini` et `.adds/NickelHardcover/LICENSES.txt`, relatifs à la racine du stockage USB. Les notices MIT conservent les copyrights Ava Johnson, Patrick Gaskin et Nickelite contributors.

Le ZIP doit être **fusionné** avec les dossiers USB existants, jamais utilisé pour les remplacer. La CLI reste physiquement à côté de `config.ini`, au chemin `/mnt/onboard/.adds/NickelHardcover/cli`. Aucun script de premier démarrage, chemin `../`, fichier `config.ini`, cache ou session personnelle n'est distribué ; aucune suppression ni migration de données n'est nécessaire. `Kobo.tgz` seul ne suffit pas à installer ou mettre à jour la CLI. Le script d'empaquetage refuse les binaires non ARM hard-float et les plugins liés au mauvais Qt.

## Backend VNC réservé à l'émulation

```sh
docker build --target build -t bookwise-qt6-sdk-build \
  -f toolchain/qt6/Dockerfile toolchain/qt6
mkdir -p .amp/in/qt6-vnc
docker run --rm --network none \
  -v "$PWD/toolchain/qt6/rebuild-vnc.sh:/rebuild-vnc.sh:ro" \
  -v "$PWD/.amp/in/qt6-vnc:/out" bookwise-qt6-sdk-build sh /rebuild-vnc.sh
```

Ou `mise run toolchain::qt6::vnc`. Le résultat `.amp/in/qt6-vnc/libqvnc-repaint.so` corrige le repaint et convertit les gestes VNC en événements tactiles. Il doit remplacer le backend VNC du système invité uniquement, jamais entrer dans un paquet de production. Utiliser un conteneur neuf de l'étape `build` : les assertions attendent des sources non encore modifiées.

Un SDK compilé peut être transféré sans reconstruire Qt avec `docker save bookwise-nickeltc-qt6 | gzip > bookwise-nickeltc-qt6.docker.tar.gz`, puis `gzip -dc bookwise-nickeltc-qt6.docker.tar.gz | docker load` sur l'autre hôte. Les chemins `/tc/arm-kobo-linux-gnueabihf` sont absolus : transférer l'image complète plutôt que déplacer uniquement ce dossier. Le backend VNC est un fichier ARM indépendant à transférer séparément.
