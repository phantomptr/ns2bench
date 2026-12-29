# Général

## Qu’est-ce que NS2Bench ?

Un banc pour une Nintendo Switch 2 posée sur votre bureau. Il affiche l’image et le son de la console sur votre ordinateur et vous permet, à vous ou à un agent IA, d’appuyer sur ses boutons. Vous pouvez enregistrer des clips, lire le texte à l’écran et lancer des tests reproductibles.

## À qui s’adresse-t-il ?

Aux développeurs qui testent un logiciel sur du vrai matériel, aux personnes qui automatisent des vérifications répétitives, aux expériences d’accessibilité, et à tous ceux qui veulent qu’un agent IA utilise une console pendant qu’ils regardent.

## Modifie-t-il ma console ?

Non. NS2Bench fait seulement ce que font une télé et une manette filaire : il reçoit le HDMI et appuie sur des boutons via USB. Rien n’est installé sur la console. Il fonctionne avec n’importe quelle Switch 2 telle qu’elle sort de sa boîte, quelle que soit la version du système : aucun jailbreak, aucune modification ni aucun homebrew n’est nécessaire. Une console jailbreakée fonctionne aussi. Seule exception, et seulement si vous le voulez : sur une Switch 2 avec kaiHEN, vous pouvez installer le plugin de la console, un petit programme, au lieu d’utiliser un appareil d’entrée.

## La console va-t-elle en ligne ?

Non. NS2Bench ne donne jamais accès à internet à la console. La capture et l’entrée USB n’ont besoin d’aucun réseau. Le réseau optionnel de la console répond seulement à son test de connexion et ne transmet jamais de trafic. Voir [Réseau hors ligne pour la console](#offline-console-network).

## Est-ce gratuit ?

Oui. NS2Bench est gratuit et open source sous licence GPL-3.0. Vous pouvez l’utiliser, le modifier et le partager. Quand vous le transmettez, modifié ou non, conservez la mention « NS2Bench, created by PhantomPtr » et la licence ; pour une version modifiée, proposez aussi son code source à ceux qui la reçoivent et indiquez qu’elle est modifiée (voir NOTICE). S’il vous est utile, vous pouvez [le soutenir](README.md#support).

## Est-ce affilié à Nintendo ?

Non. NS2Bench est un projet indépendant. Nintendo Switch est une marque de Nintendo.

# Installation

## De quoi ai-je besoin ?

Une carte de capture pour la vidéo et le son (toujours), et un appareil d’entrée si vous voulez appuyer sur des boutons :

- une carte Linux avec un port USB device (Luckfox Pico Pro/Max, Raspberry Pi Zero 2 W, Pi 4/5),
- ou un Raspberry Pi Pico avec un adaptateur USB-UART 3,3 V,
- ou un module CH9329 (clavier et souris uniquement),
- ou, sur une Switch 2 avec kaiHEN, le plugin de la console : aucun appareil d’entrée, mais pas de clavier ni de souris non plus.

Le [guide d’installation](docs/setup/README.md) contient un schéma et les étapes pour chacun.

## Que dois-je installer sur mon ordinateur ?

- **macOS :** rien ; autorisez simplement Caméra, Micro et Réseau local. `brew install ffmpeg` si vous voulez enregistrer des clips.
- **Windows :** ffmpeg (`winget install Gyan.FFmpeg`), et un pilote CH340/CP210x si votre adaptateur série en a besoin.
- **Linux :** ffmpeg (le `.deb` l’installe) et les groupes `video` et `dialout` (`sudo usermod -aG video,dialout $USER`).

Voir [Avant de commencer](docs/setup/README.md#before-you-start-your-computer).

## Quel appareil d’entrée choisir ?

Si vous voulez tous les boutons, y compris C, GL et GR, utilisez une carte Linux : son mode Pro présente à la console une vraie manette Pro Switch 2. Un Pico est l’option manette la moins chère (tous les boutons sauf C, GL et GR). Un CH9329 ne fournit qu’un clavier et une souris. Vous pouvez commencer en visualisation seule et ajouter un appareil d’entrée plus tard. Sur une Switch 2 avec kaiHEN, vous pouvez vous passer d’appareil : le plugin de la console a tous les boutons de la manette, mais pas de clavier ni de souris, et il ne peut pas réveiller une console en veille.

## Ai-je besoin de la station d’accueil ?

La console doit pouvoir sortir du HDMI, ce qui passe normalement par la station d’accueil. L’appareil d’entrée se branche sur l’un de ses ports USB.

## Puis-je utiliser plusieurs consoles ?

Oui. Donnez à chaque console sa propre carte de capture et ajoutez-la dans **Réglages → Consoles**. Un clic sur son image l’affiche en grand. Les consoles peuvent partager un périphérique d’entrée : son câble est branché sur une seule console à la fois, et les appuis n’arrivent que là. Une Switch 1 fonctionne aussi. Voir [Plusieurs consoles](setup.md#several-consoles) dans le guide d’installation.

## Puis-je l’utiliser sans appareil d’entrée ?

Oui. Choisissez **Visualisation seule (sans appareil d’entrée)** dans Réglages → Appareils. Vous pouvez regarder, écouter, faire des captures d’écran, enregistrer des clips et lire le texte à l’écran. Sur une Switch 2 avec kaiHEN, vous pouvez aussi appuyer sur les boutons sans appareil, avec le plugin de la console.

## Où régler la carte de capture ?

Dans le panneau **Vidéo** à droite de la fenêtre principale. Il ne liste que les formats proposés par votre carte.

## Où régler l’appareil d’entrée ?

Dans **Réglages → Appareils**. Les changements s’appliquent sans redémarrer ; l’ancienne connexion relâche d’abord tous les boutons.

## L’app peut-elle installer le Bridge, le firmware du Pico ou l’assistant réseau ?

Oui, dans **Réglages → Installer**. **Flasher le Pico** met le firmware Bridge sur un Raspberry Pi Pico (maintenez BOOTSEL en le branchant). **Installer sur la carte** installe ou met à jour le Bridge sur une carte Linux via SSH (configurez d’abord la connexion par clé). **Installer l’assistant** exécute l’assistant réseau hors ligne comme service sous macOS ou Linux. Les téléchargements proviennent de la version correspondant à l’app et sont vérifiés avant utilisation. **Installer sur la console** met le plugin de la console sur une Switch 2 avec kaiHEN.

## Comment savoir si ça marche ?

La pastille **vidéo** de la barre du haut passe au vert avec une fréquence d’images, et la pastille **Bridge** passe au vert quand la console a accepté l’appareil d’entrée. **Diagnostic** dans la barre du haut copie un résumé complet de l’état.

# Capture et son

## Quelles cartes de capture fonctionnent ?

Toute carte de capture HDMI USB (UVC). L’objectif est 1080p60. Testée : UGREEN 15389 (MS2130), en 1080p60 et 1440p30.

Sous Windows, les cartes internes (PCIe) comme l’Elgato 4K Pro fonctionnent aussi, si elles apparaissent dans OBS comme **Video Capture Device**. Choisissez la carte dans **Vidéo → Appareil** et son son dans **Vidéo → Son** (ou laissez Son en automatique). NS2Bench demande à la carte une taille et une fréquence d’images qu’elle propose. Si la carte refuse quand même, NS2Bench revient au réglage par défaut de la carte, comme OBS. Si les couleurs paraissent délavées, désactivez le HDR sur la console, ou la sortie HDR dans le logiciel de la carte.

## Puis-je utiliser OBS en même temps ?

Sur macOS, oui : NS2Bench partage la carte avec OBS et ne la lui prend jamais. Sur Windows et Linux, ffmpeg a généralement besoin de la carte pour lui seul ; fermez donc les autres apps qui l’utilisent.

## Il n’y a pas d’image.

Vérifiez que la console est sur sa station et allumée, que le câble HDMI va dans l’**entrée** de la carte, et que la bonne carte est sélectionnée dans le panneau Vidéo. Sur macOS, autorisez la **Caméra** pour NS2Bench dans Réglages Système → Confidentialité et sécurité. Lancez **Diagnostic** pour plus de détails.

## Il n’y a pas de son.

Cliquez sur **Son coupé** dans la barre du haut pour activer le son. Sur macOS, autorisez le **Micro** pour NS2Bench. Si vous avez deux cartes de capture identiques, NS2Bench associe le son à l’image selon la position USB.

## Combien de CPU la capture utilise-t-elle ?

Sur macOS, environ 12 % d’un cœur en 1080p60 (JPEG et H.264 matériels). Sur Linux, le flux des cartes MJPEG est transmis sans réencodage.

# Appareils d’entrée

## La pastille Bridge reste rouge.

- **Carte Linux :** vérifiez que la carte est alimentée et joignable à l’adresse indiquée dans Réglages → Appareils, et que le fichier de jeton correspond au jeton de la carte.
- **Pico :** vérifiez le port série et que le débit est de 921600 bauds ; TX et RX doivent être croisés (TX de l’adaptateur → GP1 du Pico, RX de l’adaptateur → GP0 du Pico) et GND doit être relié.
- **CH9329 :** utilisez le débit du module (généralement 9600).

Vérifiez ensuite que l’appareil d’entrée est branché sur le port USB de la console et que la console est réveillée.

## Les appuis ne sont pas pris en compte.

La Switch 2 exige qu’un appui dure au moins 50 ms environ. NS2Bench maintient chaque appui au moins 75 ms. Si Bridge est vert mais que rien ne se passe, la console est peut-être en veille ou affiche un écran assombri : le premier appui ne fait que la réveiller.

## Comment obtenir C, GL et GR ?

GL et GR sont les deux boutons arrière de la manette Pro Nintendo Switch 2 ; les Joy-Con 2 n’en ont pas. Pour les utiliser (ainsi que C), utilisez une carte Linux et choisissez **La console voit → manette Pro** dans le panneau Pilotage. La console voit alors une manette Pro Switch 2. Sinon, C sert de raccourci GameChat. Le plugin de la console a aussi les trois. Le rôle de GL et GR se règle sur la console.

## Puis-je utiliser ma propre manette ?

Oui. Branchez-la sur l’ordinateur ; NS2Bench l’associe selon la position des boutons (le bouton frontal du bas est B).

## Puis-je changer les touches ou utiliser le turbo et des macros ?

Oui, dans **Réglages → Boutons**. Cliquez sur une touche ou un bouton de manette et appuyez sur le nouveau. Un bouton peut aussi se répéter tant que vous le maintenez (turbo) ou rester enfoncé jusqu’au prochain appui. **Enregistrer une macro** enregistre une suite d’appuis qu’une seule touche rejoue.

## Puis-je taper au clavier ?

Choisissez **Votre clavier envoie → Clavier et souris** dans le panneau Pilotage. La console voit un vrai clavier USB. Il faut une carte Linux, un Pico en mode standard ou un CH9329.

## Puis-je jouer sur mon téléphone ou ma tablette ?

Oui. Activez **Vue sur téléphone** dans **Réglages → Téléphone** et scannez le code avec l’appareil photo du téléphone. Il doit être sur le même réseau domestique ; il n’y a rien à installer. Vous pouvez aussi n’autoriser que l’affichage. Toute personne ayant le lien peut l’utiliser et la connexion n’est pas chiffrée : activez-la uniquement sur un réseau de confiance. Elle se désactive quand NS2Bench se ferme.

## Que se passe-t-il quand la console se met en veille ?

Une carte alimentée par l’USB de la console perd son alimentation et redémarre quand la console se réveille. NS2Bench se reconnecte tout seul. Les appuis faits pendant que Bridge est hors ligne sont abandonnés, jamais rejoués plus tard.

## NS2Bench peut-il sortir la console de veille ?

Oui, avec un peu d’aide. Un écran assombri se réveille à la moindre pression, ce que NS2Bench fait tout seul. La mise en veille, un plantage ou une console éteinte demandent l’une de ces solutions, à régler dans **Réglages → Appareils → Alimentation et réveil** :

- **HDMI-CEC (rien de mécanique) :** un adaptateur USB-CEC (par exemple de Pulse-Eight) placé sur le câble HDMI entre la station d’accueil et la carte d’acquisition envoie le « allumer » qu’enverrait un téléviseur. Activez sur la console **Paramètres de la console → Sortie TV → Synchroniser avec l’état d’alimentation du téléviseur**, et installez libcec sur l’ordinateur (`brew install libcec` sur Mac). Cela permet aussi de mettre la console en veille.
- **Une commande de bouton d’alimentation :** pour un presse-bouton comme un SwitchBot, un webhook Home Assistant ou un relais. C’est le seul moyen de revenir après un plantage ou une console éteinte.

Ensuite, **Réveiller la console** (dans l’écran sans image, la recherche, l’API `POST /api/power`, l’outil MCP `power` et `ns2bench power wake`) essaie CEC, puis le bouton d’alimentation si vous l’autorisez, puis une pression. La Switch 2 n’a pas de Wake-on-LAN, et une carte alimentée par le port USB de la console s’éteint environ 7 secondes après la mise en veille ; elle redémarre quand la console se réveille, et NS2Bench se reconnecte tout seul en 30 secondes environ.

## Comment passer de ma carte au plugin de la console ?

Dans la fenêtre principale : **Les boutons passent par** dans le panneau de la manette, **Carte** ou **Plugin de la console**. Ce choix apparaît pour une Switch 2 dont l’adresse réseau est renseignée. Il se trouve aussi dans **Réglages → Consoles → Manette**. NS2Bench retient le choix pour chaque console.

## Le plugin de la console ne répond pas.

Le plus souvent, la console a été redémarrée : ouvrez de nouveau **NS2Bench console plugin** dans hbmenu. Pour qu’il démarre avec la console, appuyez-y sur **A** ; cela n’a pas encore été essayé avec un vrai redémarrage. Vérifiez aussi que la console est réveillée, sur le même réseau que l’ordinateur, et qu’elle a toujours l’adresse IP indiquée. S’il est connecté mais qu’un programme ignore les boutons, ce programme n’accepte peut-être qu’une seule manette : éteignez les autres.

# Réseau hors ligne pour la console

## Ai-je besoin d’un réseau ?

Non. La capture et l’entrée USB fonctionnent sans réseau. Le réseau de la console sert uniquement aux outils qui dialoguent avec la console sur un LAN.

## Comment donner à la console un LAN sans internet ?

Reliez l’Ethernet de la console (port de la station ou adaptateur USB) à un adaptateur Ethernet dédié sur votre Mac ou ordinateur Linux et lancez `ns2bench-netd`. Il distribue les adresses et répond uniquement au test de connexion. Vous pouvez aussi utiliser un routeur, un VLAN ou un réseau Wi-Fi avec internet bloqué. Voir le [guide d’installation](docs/setup/README.md#optional-offline-console-network).

## Puis-je désactiver le blocage d’internet ?

Non. Ce n’est pas un réglage. NS2Bench ne transmet, ne NATe ni ne proxifie jamais le trafic de la console, et n’interroge jamais un serveur DNS en amont.

## Je suis sous Windows.

Le service réseau fonctionne sur macOS et Linux. Sous Windows, lancez-le sur une carte Linux ou un PC qui gère le port Ethernet de la console et pilotez-le depuis l’onglet Réseau ([assistant distant](docs/REFERENCE.md#remote-helper-windows-hosts)), ou utilisez un routeur avec internet bloqué.

# Agents et API

## Quels agents fonctionnent ?

Tout client MCP : Claude Code, Codex, opencode et d’autres. Réglages → API et MCP affiche une configuration prête à copier.

## Puis-je arrêter un agent ?

Oui. **Bloquer les agents (manuel uniquement)** dans le panneau Pilotage arrête immédiatement l’entrée des agents. Vous seul, depuis la fenêtre NS2Bench, pouvez le désactiver.

## L’API est-elle sûre sur mon réseau ?

Le moteur n’écoute que sur `127.0.0.1` par défaut. Écouter sur une autre adresse exige un jeton. Les pages web d’autres sites ne peuvent pas lui envoyer de commandes.

## Où l’API est-elle documentée ?

Dans [docs/REFERENCE.md](docs/REFERENCE.md#agents-mcp-and-http-api).

# App et mises à jour

## Comment fonctionnent les mises à jour ?

NS2Bench vérifie les versions GitHub au démarrage, toutes les 6 heures et quand vous ouvrez Réglages → Mises à jour. Il télécharge la nouvelle version en arrière-plan et l’installe quand vous fermez NS2Bench (ou tout de suite avec **Redémarrer maintenant**). Chaque téléchargement est vérifié avec le SHA-256 de la version, et sur macOS avec la signature de NS2Bench, avant l’installation. Chaque partie peut être désactivée dans Réglages → Mises à jour. Si GitHub ne répond pas, NS2Bench récupère la mise à jour sur SourceForge (à partir de la 0.0.50) ; **Mettre à jour depuis** permet de changer cela. Le .deb Linux demande votre mot de passe : il ne s’installe donc que si vous cliquez sur **Installer et redémarrer** (à partir de la 0.0.49).

## macOS dit que l’app est endommagée ou ne peut pas être vérifiée.

Des messages comme « Apple n’a pas pu confirmer que « NS2Bench-….dmg » ne contenait pas de logiciel malveillant », « NS2Bench est endommagé » ou « ne peut pas être ouvert car Apple ne peut pas le vérifier ». NS2Bench est signé mais pas notarisé par Apple (cela demande un Apple Developer ID payant), donc macOS le bloque quand il est téléchargé dans un navigateur. Autorisez-le une fois :

- Avant d’ouvrir le .dmg, dans Terminal : `xattr -dr com.apple.quarantine ~/Downloads/NS2Bench-*.dmg`, puis ouvrez-le et glissez NS2Bench dans Applications.
- S’il est déjà dans Applications : `xattr -dr com.apple.quarantine /Applications/NS2Bench.app`
- Sans Terminal : cliquez sur **Terminé**, ouvrez **Réglages Système → Confidentialité et sécurité**, faites défiler vers le bas, cliquez sur **Ouvrir quand même** à côté de NS2Bench et rouvrez-le (pour le .dmg, puis une fois encore pour l’app si demandé).

Les mises à jour depuis l’app (**Réglages → Mises à jour**) ne déclenchent pas cela : vous ne le faites qu’à la première installation.

## Windows dit qu’il a protégé mon PC.

Choisissez **Informations complémentaires → Exécuter quand même**. Le programme d’installation n’est pas encore signé avec un certificat payant.

## Mon téléphone n’arrive pas à ouvrir la vue sur téléphone.

Vérifiez qu’il est sur le même réseau que l’ordinateur (pas en données mobiles ni sur un Wi-Fi invité) et que **Réglages → Téléphone** l’indique toujours comme activée : chaque activation crée un nouveau lien. Si la page ne se charge pas du tout, le pare-feu de l’ordinateur la bloque sans doute : autorisez les connexions entrantes pour NS2Bench.

## macOS redemande la Caméra ou le Micro après une mise à jour.

Depuis la 0.0.3, chaque version de NS2Bench porte la même signature : macOS demande une fois et s’en souvient, même après un redémarrage ou une mise à jour. En venant de la 0.0.2 ou plus ancienne, il demande une dernière fois.

## Comment changer le thème ou la langue ?

Réglages → Apparence. Le bouton lune dans la barre du haut bascule entre clair et sombre.

## Où sont mes clips, captures d’écran et journaux ?

Dans `~/.ns2bench/` : clips, rapports de test et un fichier journal par jour dans `~/.ns2bench/logs` (conservé 7 jours). Les captures d’écran vont dans votre dossier Téléchargements. Rien n’est envoyé nulle part.

## NS2Bench peut-il me prévenir ?

Oui. **Réglages → Notifications** active des notifications de bureau quand le Bridge ou l’image se coupe, quand des tests et des clips se terminent, quand un agent commence à piloter ou quand une mise à jour est prête. Par défaut, elles ne s’affichent que lorsque NS2Bench est en arrière-plan.

## Comment créer un test ?

Cliquez sur **Tests et clips** dans la barre du haut, puis sur **Enregistrer un test**, et jouez. NS2Bench note chaque bouton et son moment. Choisissez ensuite **Ajouter une vérification à la fin**, pour que le test regarde l’écran, puis **Enregistrer le test**. Si une exécution échoue, vous voyez l’étape, une capture d’écran et la vidéo des instants précédents. Sous **Lancer mes tests automatiquement**, vous choisissez l’heure et les jours.

## Comment installer l’outil en ligne de commande ?

**Réglages → Installer → Installer l’outil en ligne de commande** place `ns2bench` dans votre PATH (macOS peut demander votre mot de passe une fois ; le `.deb` Linux l’installe déjà). Lancez ensuite `ns2bench --help`. Il peut faire tout ce que font l’API et MCP.

# Dépannage

## Comment signaler un bug ?

Cliquez sur **Aide** dans la barre du haut, puis sur **Enregistrer le rapport** (un zip avec les journaux, l’état et une capture d’écran ; sans jetons), et joignez-le à une [issue GitHub](https://github.com/phantomptr/ns2bench/issues/new/choose).

Si NS2Bench se ferme dès l’ouverture, créez le rapport sans la fenêtre : lancez `ns2bench report` (ou `ns2bench-app report` ; sous Windows, `"%LOCALAPPDATA%\NS2Bench\ns2bench-app.exe" report`). Il est enregistré dans Téléchargements et contient les rapports de plantage (`crash-….txt` dans `~/.ns2bench/logs`) et les traces de démarrage. Si un appareil provoque le plantage, démarrez avec `--safe` pour que la fenêtre s’ouvre : sans capture, commandes ni son.

## J’ai trouvé un problème de sécurité. Où le signaler ?

Signalez-le en privé, pas dans une issue publique : ouvrez **[Signaler un problème de sécurité](https://github.com/phantomptr/ns2bench/security/advisories/new)** sur GitHub. Seuls vous et PhantomPtr pouvez le voir. Pas de compte GitHub ? Dites sur le [Discord UndefinedLab](https://discord.gg/fzK3xddtrM) que vous avez trouvé un problème de sécurité, sans donner de détails, et vous recevrez un moyen privé de les envoyer.

## Que signifient les couleurs du journal ?

Les lignes bleues sont l’activité normale, les lignes ambre des avertissements qui peuvent se résoudre seuls, et les lignes rouges demandent votre intervention. Pour les problèmes que NS2Bench reconnaît, un encadré bleu sous la ligne explique ce qui s’est passé et quoi faire. **Problèmes** dans le panneau Journaux n’affiche que les avertissements et les erreurs ; **Tout** ajoute des détails comme chaque appel d’API.

## Que fait doctor ?

**Aide → Lancer la vérification** dans l’app (ou `ns2bench doctor`) vérifie la vidéo, l’image de la console, l’OCR, le Bridge, l’état USB, la calibration et l’isolation réseau, puis indique quelle partie est en panne et quoi faire. `--probe` appuie aussi sur RIGHT et LEFT dans le menu HOME pour tester l’entrée de bout en bout.

## Où demander de l’aide ?

Sur [UndefinedLab Discord](https://discord.gg/fzK3xddtrM).
