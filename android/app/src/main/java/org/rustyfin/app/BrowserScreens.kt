package org.rustyfin.app

import androidx.compose.foundation.background
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.AccountCircle
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.outlined.ArrowDropDown
import androidx.compose.material.icons.outlined.Clear
import androidx.compose.material.icons.outlined.Home
import androidx.compose.material.icons.automirrored.outlined.List
import androidx.compose.material.icons.outlined.MoreVert
import androidx.compose.material.icons.outlined.PlayArrow
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import org.rustyfin.bridge.BrowseLibrary
import org.rustyfin.bridge.GridSize
import org.rustyfin.bridge.HomeCard
import org.rustyfin.bridge.HomeRow
import org.rustyfin.bridge.LibraryFilter
import org.rustyfin.bridge.LibrarySort
import org.rustyfin.bridge.SearchCategory
import org.rustyfin.bridge.SettingsChange
import org.rustyfin.bridge.Title

private fun Title.stableKey() = "${key.origin}:${key.id}"
private fun Title.canResume() = kind == "Movie" || kind == "Episode" || kind == "Video" || kind == "MusicVideo"

private fun PhoneModel.cardAccount(title: Title) =
    profiles.takeIf { it.size > 1 }?.firstOrNull { it.key == title.key.origin }?.name

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun BrowserHome(model: PhoneModel, body: @Composable (Modifier) -> Unit) {
    var more by remember { mutableStateOf(false) }
    val largeText = LocalDensity.current.fontScale > 1.3f
    val navHeight = if (LocalConfiguration.current.screenWidthDp < 360) 76.dp else 64.dp

    fun select(tab: HomeTab) {
        when (tab) {
            HomeTab.DISCOVER -> model.openDiscover()
            HomeTab.MOVIES -> model.selectLibrary(BrowseLibrary.MOVIES)
            HomeTab.SHOWS -> model.selectLibrary(BrowseLibrary.SHOWS)
            HomeTab.COLLECTIONS -> model.selectLibrary(BrowseLibrary.COLLECTIONS)
        }
    }

    val discover = model.tab == HomeTab.DISCOVER && !model.libraryOffline
    Column(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Bottom))) {
        if (!discover) BrowserHeader(model)
        body(Modifier.weight(1f).fillMaxWidth().then(if (discover) Modifier else
            Modifier.windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal))))
        if (largeText) {
            PrimaryScrollableTabRow(
                selectedTabIndex = if (more) HomeTab.entries.size else model.tab.ordinal,
                modifier = Modifier.windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal)),
                containerColor = Panel, edgePadding = 8.dp,
            ) {
                for (tab in HomeTab.entries) Tab(selected = model.tab == tab, onClick = { select(tab) },
                    text = { Text(tab.label, maxLines = 1, softWrap = false) }, icon = { HomeTabIcon(tab) })
                Tab(selected = more, onClick = { more = true }, text = { Text("More") },
                    icon = { Icon(Icons.Outlined.MoreVert, null) })
            }
        } else NavigationBar(containerColor = Panel, windowInsets = WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal),
            modifier = Modifier.height(navHeight)) {
            for (tab in HomeTab.entries) {
                NavigationBarItem(
                    selected = model.tab == tab,
                    onClick = { select(tab) },
                    icon = { HomeTabIcon(tab) },
                    label = { Text(tab.label, maxLines = 2, style = MaterialTheme.typography.labelSmall) },
                    colors = NavigationBarItemDefaults.colors(
                        indicatorColor = Selected,
                        selectedIconColor = PrimaryText, selectedTextColor = PrimaryText,
                    ),
                )
            }
            NavigationBarItem(selected = more, onClick = { more = true },
                icon = { Icon(Icons.Outlined.MoreVert, null) }, label = { Text("More") })
        }
    }
    if (more) {
        ModalBottomSheet(onDismissRequest = { more = false }, containerColor = Panel) {
            listOf(
                "Search" to model::openSearch,
                "Downloaded library" to model::openDownloadedLibrary,
                "Download activity" to model::openDownloads,
                "Settings" to model::openSettings,
                "Add account" to { model.addAccount(true) },
            ).forEach { (name, action) ->
                ListItem(
                    headlineContent = { Text(name) },
                    modifier = Modifier.clickable { more = false; action() },
                    colors = ListItemDefaults.colors(containerColor = Panel),
                )
            }
            Spacer(Modifier.height(16.dp))
        }
    }
}

@Composable
private fun HomeTabIcon(tab: HomeTab) {
    when (tab) {
        HomeTab.DISCOVER -> Icon(Icons.Outlined.Home, null)
        HomeTab.MOVIES -> Icon(Icons.Outlined.PlayArrow, null)
        HomeTab.SHOWS -> Icon(painterResource(R.drawable.ic_shows), null)
        HomeTab.COLLECTIONS -> Icon(Icons.AutoMirrored.Outlined.List, null)
    }
}

@Composable
private fun BrowserHeader(model: PhoneModel, overlay: Boolean = false) {
    val compact = LocalConfiguration.current.screenWidthDp < 355
    val landscape = LocalConfiguration.current.screenWidthDp > LocalConfiguration.current.screenHeightDp
    val header = if (overlay) Modifier.background(Brush.verticalGradient(listOf(
        Color.Black.copy(alpha = .88f), Color.Black.copy(alpha = .60f), Color.Black.copy(alpha = .25f)))) else Modifier.background(Canvas)
    Column(Modifier.fillMaxWidth().then(header).windowInsetsPadding(
        WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal + WindowInsetsSides.Top))) {
        Row(Modifier.fillMaxWidth().heightIn(min = 55.dp).padding(start = 16.dp, end = 4.dp),
            verticalAlignment = Alignment.CenterVertically) {
            if (compact) androidx.compose.foundation.Image(painterResource(R.drawable.rustyfin_mark),
                "RustyFin", Modifier.size(36.dp))
            else RustyFinWordmark(Modifier.width(116.dp).aspectRatio(4f))
            Spacer(Modifier.weight(1f))
            CastRouteButton(model.cast)
            IconButton(onClick = model::openSearch) { Icon(Icons.Outlined.Search, "Search") }
            IconButton(onClick = model::openDownloads) {
                BadgedBox(badge = { if (model.transferActivity != null) Badge() }) {
                    Icon(painterResource(R.drawable.ic_download), "Downloads", Modifier.size(22.dp))
                }
            }
            IconButton(onClick = model::openSettings) { Icon(Icons.Outlined.Settings, "Settings") }
        }
        if (!landscape || model.profiles.size > 1) FlowRow(Modifier.fillMaxWidth().padding(start = 16.dp, end = 8.dp),
            horizontalArrangement = Arrangement.SpaceBetween) {
            Text("Active account · ${model.profile?.name.orEmpty()}", Modifier.align(Alignment.CenterVertically),
                color = Secondary, style = MaterialTheme.typography.labelMedium, maxLines = 1,
                overflow = TextOverflow.Ellipsis)
            var open by remember { mutableStateOf(false) }
            Box {
                FilledTonalButton(onClick = { open = true }, enabled = !model.busy,
                    colors = ButtonDefaults.filledTonalButtonColors(containerColor = Panel)) {
                    Text("Library · ${model.libraryProfile?.name.orEmpty()}", maxLines = 1)
                    Icon(Icons.Outlined.ArrowDropDown, null, Modifier.size(18.dp))
                }
                DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
                    for (profile in model.profiles) DropdownMenuItem(
                        text = { Text("Browse ${profile.name}") },
                        onClick = { open = false; model.browse(profile) },
                    )
                    DropdownMenuItem(text = { Text("Add account") }, onClick = { open = false; model.addAccount(true) })
                }
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun OfflineLibraryBanner(model: PhoneModel) {
    Surface(color = Panel, modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 6.dp),
        shape = RoundedCornerShape(8.dp)) {
        FlowRow(
            modifier = Modifier.padding(start = 12.dp, end = 4.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(if (model.libraryNeedsSignIn) "Jellyfin sign-in expired" else "Offline",
                Modifier.align(Alignment.CenterVertically), color = PrimaryText)
            if (model.libraryNeedsSignIn) {
                TextButton(onClick = model::reauthenticateLibrary) { Text("Sign in again") }
            }
            TextButton(onClick = model::openDownloadedLibrary) {
                Icon(painterResource(R.drawable.ic_download), null, Modifier.size(16.dp))
                Spacer(Modifier.width(6.dp))
                Text("Downloaded library")
            }
        }
    }
}

@Composable
internal fun DiscoverScreen(model: PhoneModel) {
    if (model.libraryOffline) {
        Column(Modifier.verticalScroll(androidx.compose.foundation.rememberScrollState())) {
            OfflineLibraryBanner(model)
            RecoveryActions(model)
        }
        return
    }
    val state = model.destinations
    val snapshot = state.discover
    val rows = snapshot?.rows.orEmpty()
    val featured = snapshot?.featured.orEmpty()
    if (rows.isEmpty() && featured.isEmpty()) {
        val failed = snapshot?.partial == true || state.discoverError != null
        Column(Modifier.verticalScroll(androidx.compose.foundation.rememberScrollState())) {
            BrowserHeader(model)
            if (state.discoverLoading) CircularProgressIndicator()
            else Notice(if (failed) "Discover is unavailable" else "Nothing to show on Discover", "Refresh Discover") {
                state.loadDiscover(force = true)
            }
            RecoveryActions(model, browse = true)
        }
        return
    }
    Box(Modifier.fillMaxSize()) {
        LazyColumn(
            Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 16.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            if (featured.isEmpty()) item("bar") { BrowserHeader(model) }
            // Keep the first visible key stable while shelves and Featured arrive independently.
            if (featured.isNotEmpty() || state.discoverLoading) item("featured") {
                if (featured.isNotEmpty()) {
                    FeaturedCarousel(model, featured)
                } else {
                    Box(Modifier.fillMaxWidth().height(160.dp), contentAlignment = Alignment.Center) {
                        CircularProgressIndicator(Modifier.size(32.dp))
                    }
                }
            }
            if (snapshot?.partial == true || state.discoverError != null) item("partial") {
                Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text("Some shelves are unavailable", Modifier.weight(1f), color = Secondary)
                    TextButton(onClick = { state.loadDiscover(force = true) }) { Text("Retry Discover") }
                }
            }
            items(rows, key = { it.id.toInt() }) { row -> HomeShelf(model, row) }
            if (state.discoverLoading) item("loading") {
                LinearProgressIndicator(Modifier.fillMaxWidth().padding(horizontal = 16.dp))
            }
        }
        Spacer(Modifier.fillMaxWidth().windowInsetsTopHeight(WindowInsets.statusBars)
            .background(Color.Black.copy(alpha = .68f)))
    }
}

@Composable
private fun FeaturedCarousel(model: PhoneModel, cards: List<HomeCard>) {
    val pager = rememberPagerState { cards.size }
    var visible by remember { mutableStateOf(false) }
    val motion = visible && motionAllowed(model)
    val rotate = model.destinations.settings?.rotateFeatured == true && motion
    LaunchedEffect(rotate, cards.map { it.title.key }, pager.currentPage, pager.isScrollInProgress) {
        if (rotate && cards.size > 1 && !pager.isScrollInProgress) {
            delay(9_000)
            pager.animateScrollToPage((pager.currentPage + 1) % cards.size)
        }
    }
    val config = LocalConfiguration.current
    val short = config.screenHeightDp < 680 || LocalDensity.current.fontScale > 1.3f
    val heroHeight = (config.screenHeightDp * .56f).dp.coerceIn(285.dp, 515.dp)
    Column {
        Box(Modifier.onGloballyPositioned { visible = it.boundsInWindow().height > 0f }) {
            HorizontalPager(state = pager, key = { cards[it].title.stableKey() }) { index ->
                val card = cards[index]
                val art = rememberArt(model, card.title, true, false)
                val palette = rememberPalette(model, art)
                Box(Modifier.fillMaxWidth().heightIn(min = heroHeight)) {
                    CinemaBackdrop(art, palette, model.destinations.settings, Modifier.matchParentSize(),
                        motion && pager.settledPage == index && !pager.isScrollInProgress)
                    val compact = config.screenWidthDp > config.screenHeightDp && model.profiles.size == 1
                    Column(Modifier.align(Alignment.BottomStart).fillMaxWidth()
                        .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal))
                        .padding(top = if (compact) 44.dp else if (LocalDensity.current.fontScale > 1.3f) 136.dp else 108.dp)
                        .background(Brush.verticalGradient(0f to Color.Transparent, .22f to Color.Black.copy(alpha = .58f),
                            1f to Color.Black.copy(alpha = .75f)))
                        .padding(start = 18.dp, end = 18.dp, top = 40.dp, bottom = 10.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        if (model.downloadedCopy(card.title) != null) AvailabilityTag(true)
                        card.reason?.let { Text(it, color = Secondary, style = MaterialTheme.typography.labelLarge) }
                        Text(card.title.name, color = Color.White, style = if (short) MaterialTheme.typography.headlineMedium else MaterialTheme.typography.headlineLarge,
                            fontWeight = FontWeight.Bold, maxLines = 2, overflow = TextOverflow.Ellipsis)
                        Text(listOfNotNull(if (card.title.kind == "Series") "TV Show" else card.title.kind,
                            card.title.yearRating(model), model.cardAccount(card.title)).joinToString(" · "), color = Secondary,
                            style = MaterialTheme.typography.labelLarge)
                        if (!short) card.overview?.takeIf { it.isNotBlank() }?.let {
                            Text(it, maxLines = 2, overflow = TextOverflow.Ellipsis, color = Color.White)
                        }
                        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            val resume = card.resumeSeconds > 0 && card.title.canResume()
                            Button(
                                onClick = { if (resume) model.resumeFromDiscover(card.title) else model.open(card.title) },
                                enabled = !model.busy, modifier = Modifier.weight(1f).heightIn(min = 48.dp),
                                colors = ButtonDefaults.buttonColors(containerColor = Color.White, contentColor = Canvas),
                            ) {
                                Icon(Icons.Outlined.PlayArrow, null, Modifier.size(18.dp))
                                Spacer(Modifier.width(8.dp))
                                Text(if (resume) "Resume" else if (card.title.kind == "Series") "View show" else "View title")
                            }
                            var menu by remember { mutableStateOf(false) }
                            Box {
                                FilledTonalIconButton(onClick = { menu = true }) {
                                    Icon(Icons.Outlined.MoreVert, "Featured actions")
                                }
                                DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                                    DropdownMenuItem(text = { Text("Details") }, onClick = { menu = false; model.open(card.title) })
                                    DropdownMenuItem(
                                        text = { Text(if (card.title.favourite) "Remove favourite" else "Favourite") },
                                        onClick = { menu = false; model.favourite(card.title) },
                                    )
                                }
                            }
                        }
                    }
                }
            }
            BrowserHeader(model, overlay = true)
        }
        if (cards.size > 1) {
            Row(Modifier.fillMaxWidth().padding(top = 5.dp), horizontalArrangement = Arrangement.Center) {
                repeat(cards.size) { index ->
                    val selected = pager.currentPage == index
                    Box(Modifier.padding(horizontal = 3.dp).size(if (selected) 15.dp else 6.dp, 6.dp)
                        .clip(RoundedCornerShape(3.dp)).background(if (selected) PrimaryText else Muted))
                }
            }
        }
    }
}

@Composable
private fun HomeShelf(model: PhoneModel, row: HomeRow) {
    val accent = if (model.destinations.settings?.adaptiveLight != org.rustyfin.bridge.LightLevel.OFF &&
        model.destinations.settings != null && row.landscape) {
        val lead = row.cards.firstOrNull()?.title
        rememberPalette(model, rememberArt(model, lead, true, false))?.surfaceArgb?.let { Color(it.toInt()) }
    } else null
    Column(Modifier.windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal))
        .background(Brush.verticalGradient(listOf((accent ?: Selected).copy(alpha = if (accent != null) .24f else .12f),
            Color.Transparent)))) {
        HorizontalDivider(Modifier.padding(horizontal = 16.dp), color = Selected.copy(alpha = .55f))
        Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(row.name, Modifier.weight(1f).semantics { heading() }, fontWeight = FontWeight.Bold,
                style = MaterialTheme.typography.titleLarge, maxLines = 2, overflow = TextOverflow.Ellipsis)
            TextButton(onClick = { model.showShelf(row) },
                modifier = Modifier.semantics { contentDescription = "See all ${row.name}" }) { Text("See all") }
        }
        LazyRow(contentPadding = PaddingValues(horizontal = 16.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            items(row.cards, key = { it.title.stableKey() }) { card ->
                val width = LocalConfiguration.current.screenWidthDp.dp
                ShelfTile(model, card, row.landscape,
                    Modifier.width(if (row.landscape) (width - 48.dp).coerceAtMost(400.dp) else (width * .38f).coerceIn(128.dp, 178.dp)))
            }
        }
    }
}

@Composable
private fun ShelfTile(model: PhoneModel, card: HomeCard, landscape: Boolean, modifier: Modifier = Modifier) {
    val title = card.title
    val saved = model.downloadedCopy(title)
    val action = modifier.clip(MaterialTheme.shapes.medium)
        .clickable(enabled = !model.busy, role = Role.Button, onClickLabel = "Details") { model.open(title) }
    val episode = landscape && title.kind == "Episode"
    val series = card.seriesName?.takeIf { episode && it.isNotBlank() }
    Column(action.then(if (landscape) Modifier.background(Panel) else Modifier),
        verticalArrangement = Arrangement.spacedBy(5.dp)) {
        Box {
            Poster(model, title, landscape, if (landscape) Modifier.fillMaxWidth().aspectRatio(2.4f)
                else Modifier.fillMaxWidth().aspectRatio(2f / 3f))
            FormatBadge(model, title)
            if (landscape && card.progress > 0) ProgressLine(card.progress, Modifier.align(Alignment.BottomCenter))
        }
        Column(Modifier.padding(horizontal = if (landscape) 12.dp else 2.dp),
            verticalArrangement = Arrangement.spacedBy(3.dp)) {
            Text(series ?: title.name, style = MaterialTheme.typography.titleMedium,
                maxLines = 3, overflow = TextOverflow.Ellipsis)
            if (episode) Text(listOfNotNull(title.episodeNumber(), title.name.takeIf { series != null })
                .joinToString(" · "), style = MaterialTheme.typography.bodyMedium, maxLines = 2, overflow = TextOverflow.Ellipsis)
            val metadata = listOfNotNull(title.yearRating(model), model.cardAccount(title)).joinToString(" · ")
            if (metadata.isNotEmpty()) Text(metadata, style = MaterialTheme.typography.bodySmall, color = Secondary)
            card.reason?.let { Text(it, color = Secondary, style = MaterialTheme.typography.labelSmall) }
            if (saved != null) AvailabilityTag(true)
            if (landscape && title.canResume()) {
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    TextButton(onClick = { model.resumeFromDiscover(title) }, enabled = !model.busy) {
                        Icon(Icons.Outlined.PlayArrow, null)
                        Text(if (card.resumeSeconds > 0) "Resume at ${clock(card.resumeSeconds)}" else "Play")
                    }
                    card.remainingSeconds?.let {
                        Text("${runtimeLabel(it)} left", Modifier.align(Alignment.CenterVertically),
                            color = Secondary, style = MaterialTheme.typography.labelMedium)
                    }
                }
            }
        }
    }
}

@Composable
internal fun RecoveryActions(model: PhoneModel, browse: Boolean = false) {
    FlowRow(Modifier.padding(horizontal = 12.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        if ((browse || model.downloadsVisible) && !model.libraryOffline) {
            TextButton(onClick = { model.selectLibrary(BrowseLibrary.MOVIES) }) { Text("Browse movies") }
            TextButton(onClick = { model.selectLibrary(BrowseLibrary.SHOWS) }) { Text("Browse shows") }
        }
        if (model.libraryOffline || !browse) {
            if (model.libraryNeedsSignIn) TextButton(onClick = model::reauthenticateLibrary) { Text("Sign in again") }
            else TextButton(onClick = model::reconnect) { Text("Reconnect") }
        }
        if (!model.downloadsVisible) TextButton(onClick = model::openDownloadedLibrary) { Text("Downloaded library") }
        var switch by remember { mutableStateOf(false) }
        Box {
            TextButton(onClick = { switch = true }) { Text("Switch server") }
            DropdownMenu(expanded = switch, onDismissRequest = { switch = false }) {
                for (profile in model.profiles) DropdownMenuItem(text = { Text(profile.name) },
                    onClick = { switch = false; model.browse(profile) })
                DropdownMenuItem(text = { Text("Add account") }, onClick = { switch = false; model.addAccount(true) })
            }
        }
    }
}

@Composable
internal fun ShelfScreen(model: PhoneModel) {
    val row = model.openShelf ?: return
    Column(Modifier.fillMaxSize().safeDrawingPadding()) {
        DestinationHeader(row.name, model::closeDestination)
        if (row.landscape) {
            LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(16.dp),
                verticalArrangement = Arrangement.spacedBy(16.dp)) {
                items(row.cards, key = { it.title.stableKey() }) { ShelfTile(model, it, true, Modifier.fillMaxWidth()) }
            }
        } else {
            LazyVerticalGrid(GridCells.Fixed(posterColumns(3)), contentPadding = PaddingValues(16.dp),
                horizontalArrangement = Arrangement.spacedBy(12.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
                items(row.cards, key = { it.title.stableKey() }) { ShelfTile(model, it, false) }
            }
        }
    }
}

@Composable
internal fun DestinationHeader(title: String, back: () -> Unit, compact: Boolean = false, trailing: @Composable RowScope.() -> Unit = {}) {
    Row(Modifier.fillMaxWidth().heightIn(min = 60.dp).padding(end = 14.dp), verticalAlignment = Alignment.CenterVertically) {
        IconButton(onClick = back) { Icon(Icons.AutoMirrored.Outlined.ArrowBack, "Back") }
        Text(title, Modifier.weight(1f).semantics { heading() }, style = if (compact) MaterialTheme.typography.titleMedium else MaterialTheme.typography.headlineSmall,
            maxLines = if (compact) 1 else Int.MAX_VALUE, overflow = TextOverflow.Ellipsis,
            fontWeight = FontWeight.Bold)
        trailing()
    }
    HorizontalDivider(color = Raised)
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun SearchScreen(model: PhoneModel) {
    val state = model.destinations
    val focus = LocalFocusManager.current
    Column(Modifier.fillMaxSize().safeDrawingPadding()) {
        DestinationHeader("Search", model::closeDestination)
        OutlinedTextField(
            value = state.query,
            onValueChange = state::changeQuery,
            label = { Text("Search titles") }, singleLine = true,
            shape = RoundedCornerShape(12.dp),
            colors = OutlinedTextFieldDefaults.colors(unfocusedContainerColor = Panel, focusedContainerColor = Panel,
                unfocusedBorderColor = Selected),
            leadingIcon = { Icon(Icons.Outlined.Search, null) },
            trailingIcon = {
                if (state.query.isNotEmpty()) IconButton(onClick = { state.changeQuery("") }) {
                    Icon(Icons.Outlined.Clear, "Clear search")
                }
            },
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
            keyboardActions = KeyboardActions(onSearch = { state.submitSearch(); focus.clearFocus() }),
            modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 10.dp),
        )
        val settings = state.settings
        Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(if (settings?.searchAll == true) "Connected libraries" else model.libraryProfile?.name.orEmpty(),
                Modifier.weight(1f), color = Secondary)
            FilterChip(
                selected = settings?.searchAll == true, enabled = settings != null && !state.settingsBusy,
                onClick = { state.save(SettingsChange.SearchAll(settings?.searchAll != true)) },
                label = { Text("All servers") },
            )
        }
        if (state.searchPending) LinearProgressIndicator(Modifier.fillMaxWidth())
        if (state.query.isBlank()) {
            if (state.searchHistory.isEmpty()) Column(Modifier.verticalScroll(androidx.compose.foundation.rememberScrollState())) {
                RecoveryActions(model, browse = true)
            }
            if (state.searchHistory.isNotEmpty()) {
                Text("Recent searches", Modifier.padding(16.dp), fontWeight = FontWeight.Bold)
                LazyRow(contentPadding = PaddingValues(horizontal = 16.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    items(state.searchHistory) { term ->
                        SuggestionChip(onClick = { state.changeQuery(term); state.submitSearch(); focus.clearFocus() },
                            label = { Text(term, maxLines = 1, overflow = TextOverflow.Ellipsis) })
                    }
                }
            }
            return
        }
        if (state.searchResults.isEmpty() && !state.searchPending) {
            Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                if (state.searchErrors > 0) Notice("Search is unavailable", "Retry search") { state.runSearch(false) }
                else Notice("No results", "Clear search") { state.changeQuery("") }
            }
            return
        }
        LazyColumn(Modifier.fillMaxSize().imePadding(), contentPadding = PaddingValues(16.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp)) {
            if (state.searchErrors > 0) item("errors") {
                Notice("Some search results are unavailable", "Retry search") { state.runSearch(false) }
            }
            for (section in state.searchResults) {
                val key = "${section.key.origin}:${section.key.category}"
                item("header:$key") {
                    Text("${searchCategoryLabel(section.key.category)} · ${section.profile}",
                        fontWeight = FontWeight.Bold, style = MaterialTheme.typography.titleMedium)
                }
                items(section.titles, key = { "$key:${it.stableKey()}" }) { title ->
                    Surface(onClick = { focus.clearFocus(); model.open(title) }, enabled = !model.busy,
                        shape = RoundedCornerShape(12.dp), color = Panel, modifier = Modifier.fillMaxWidth()) {
                        Row(Modifier.padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
                            Box(Modifier.width(48.dp)) { Poster(model, title) }
                            Column(Modifier.weight(1f).padding(horizontal = 12.dp)) {
                                Text(title.name, fontWeight = FontWeight.SemiBold, maxLines = 2, overflow = TextOverflow.Ellipsis)
                                Text(listOfNotNull(title.kind, title.year?.toString(), title.runtimeSeconds?.let(::runtimeLabel))
                                    .joinToString(" · "), style = MaterialTheme.typography.bodySmall, color = Secondary)
                                if (title.kind != "Person" && title.key.origin == model.libraryProfile?.key)
                                    AvailabilityTag(model.downloadedCopy(title) != null)
                            }
                            if (LocalDensity.current.fontScale <= 1.3f) {
                                Text("›", color = Muted, style = MaterialTheme.typography.headlineSmall)
                            }
                        }
                    }
                }
                if (section.offset.toInt() < section.total) item("more:$key") {
                    TextButton(enabled = section.key !in state.searchMore, onClick = { state.loadMore(section) }) {
                        Text("Load more ${searchCategoryLabel(section.key.category).lowercase()}")
                    }
                }
            }
        }
    }
}

private fun searchCategoryLabel(category: SearchCategory): String = when (category) {
    SearchCategory.MOVIES -> "Movies"
    SearchCategory.SHOWS -> "Shows"
    SearchCategory.EPISODES -> "Episodes"
    SearchCategory.PEOPLE -> "People"
    SearchCategory.VIDEOS -> "Videos"
}

@Composable
internal fun Notice(message: String, actionLabel: String, action: () -> Unit) {
    Column(Modifier.padding(14.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        Text(message, color = Secondary)
        TextButton(onClick = action) { Text(actionLabel) }
    }
}

@Composable
internal fun LibraryQueryBar(model: PhoneModel) {
    val settings = model.destinations.settings
    FlowRow(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        val filters = mapOf(LibraryFilter.ALL to "All titles", LibraryFilter.FAVOURITES to "Favourites",
            LibraryFilter.UNWATCHED to "Unwatched")
        QueryMenu(if (model.libraryFilter == LibraryFilter.ALL) "Filters" else filters.getValue(model.libraryFilter), filters) {
            model.chooseLibraryQuery(filter = it)
        }
        QueryMenu("Sort", mapOf(LibrarySort.TITLE to "Title", LibrarySort.RECENTLY_ADDED to "Recently added",
            LibrarySort.RELEASE_YEAR to "Release year")) { model.chooseLibraryQuery(sort = it) }
        if (settings != null && model.tab != HomeTab.COLLECTIONS) {
            QueryMenu("${posterColumns(settings.gridSize)}× Grid", mapOf(GridSize.SMALL to "Small posters", GridSize.MEDIUM to "Medium posters",
                GridSize.LARGE to "Large posters")) { model.destinations.save(SettingsChange.PosterGrid(it)) }
        }
    }
    HorizontalDivider(color = Raised)
}

@Composable
private fun <T> QueryMenu(label: String, options: Map<T, String>, select: (T) -> Unit) {
    var open by remember { mutableStateOf(false) }
    Box {
        FilledTonalButton(onClick = { open = true }, colors = ButtonDefaults.filledTonalButtonColors(containerColor = Panel),
            contentPadding = PaddingValues(horizontal = 10.dp)) {
            Text(label, maxLines = 1)
            Icon(Icons.Outlined.ArrowDropDown, null, Modifier.size(18.dp))
        }
        DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
            for ((key, option) in options) DropdownMenuItem(
                text = { Text(option) },
                onClick = { open = false; select(key) },
            )
        }
    }
}
