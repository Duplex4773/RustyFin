package org.rustyfin.app

import androidx.compose.foundation.background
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

    Column(Modifier.fillMaxSize().safeDrawingPadding()) {
        BrowserHeader(model)
        body(Modifier.weight(1f).fillMaxWidth())
        if (largeText) {
            PrimaryScrollableTabRow(
                selectedTabIndex = if (more) HomeTab.entries.size else model.tab.ordinal,
                containerColor = Panel, edgePadding = 8.dp,
            ) {
                for (tab in HomeTab.entries) Tab(selected = model.tab == tab, onClick = { select(tab) },
                    text = { Text(tab.label, maxLines = 1, softWrap = false) }, icon = { HomeTabIcon(tab) })
                Tab(selected = more, onClick = { more = true }, text = { Text("More") },
                    icon = { Icon(Icons.Outlined.MoreVert, null) })
            }
        } else NavigationBar(containerColor = Panel, windowInsets = WindowInsets(0), modifier = Modifier.height(navHeight)) {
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
private fun BrowserHeader(model: PhoneModel) {
    Column(Modifier.fillMaxWidth().background(Canvas)) {
        Row(Modifier.fillMaxWidth().heightIn(min = 55.dp).padding(start = 16.dp, end = 4.dp),
            verticalAlignment = Alignment.CenterVertically) {
            RustyFinWordmark(Modifier.width(124.dp).height(34.dp))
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
        FlowRow(Modifier.fillMaxWidth().padding(start = 16.dp, end = 8.dp),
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
        OfflineLibraryBanner(model)
        return
    }
    val state = model.destinations
    val snapshot = state.discover
    val rows = snapshot?.rows.orEmpty()
    val featured = snapshot?.featured.orEmpty()
    if (rows.isEmpty() && featured.isEmpty()) {
        val failed = snapshot?.partial == true || state.discoverError != null
        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
            if (state.discoverLoading) CircularProgressIndicator()
            else Notice(if (failed) "Discover is unavailable" else "Nothing to show on Discover", "Refresh Discover") {
                state.loadDiscover(force = true)
            }
        }
        return
    }
    LazyColumn(
        Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 16.dp),
        verticalArrangement = Arrangement.spacedBy(28.dp),
    ) {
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
}

@Composable
private fun FeaturedCarousel(model: PhoneModel, cards: List<HomeCard>) {
    val pager = rememberPagerState { cards.size }
    val rotate = model.destinations.settings?.rotateFeatured == true
    LaunchedEffect(rotate, cards.map { it.title.key }, pager.currentPage, pager.isScrollInProgress) {
        if (rotate && cards.size > 1 && !pager.isScrollInProgress) {
            delay(9_000)
            pager.animateScrollToPage((pager.currentPage + 1) % cards.size)
        }
    }
    Column {
        HorizontalPager(state = pager, key = { cards[it].title.stableKey() }) { index ->
            val card = cards[index]
            Box(Modifier.fillMaxWidth().heightIn(min = 400.dp)) {
                Poster(model, card.title, true, Modifier.matchParentSize())
                Box(Modifier.matchParentSize().background(Brush.verticalGradient(
                    0f to Canvas.copy(alpha = 0.10f), 0.38f to Canvas.copy(alpha = 0.30f),
                    0.76f to Canvas.copy(alpha = 0.93f), 1f to Canvas,
                )))
                if (model.downloadedCopy(card.title) != null) {
                    AvailabilityTag(true, Modifier.align(Alignment.TopEnd).padding(16.dp))
                }
                Column(Modifier.align(Alignment.BottomStart).fillMaxWidth().padding(horizontal = 18.dp, vertical = 12.dp),
                    verticalArrangement = Arrangement.spacedBy(9.dp)) {
                    card.reason?.let { Text(it, color = Secondary, style = MaterialTheme.typography.labelLarge) }
                    Text(card.title.name, color = Color.White, style = MaterialTheme.typography.headlineLarge,
                        fontWeight = FontWeight.Bold, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    Text(listOfNotNull(if (card.title.kind == "Series") "TV Show" else card.title.kind,
                        card.title.year?.toString(), model.cardAccount(card.title)).joinToString(" · "), color = Secondary,
                        style = MaterialTheme.typography.labelLarge)
                    card.overview?.takeIf { it.isNotBlank() }?.let {
                        Text(it, maxLines = 3, overflow = TextOverflow.Ellipsis, color = Color.White)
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
    Column {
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
                    Modifier.width(if (row.landscape) (width - 48.dp).coerceAtMost(400.dp) else (width * .34f).coerceIn(112.dp, 174.dp)))
            }
        }
    }
}

@Composable
private fun ShelfTile(model: PhoneModel, card: HomeCard, landscape: Boolean, modifier: Modifier = Modifier) {
    val action = modifier.clip(MaterialTheme.shapes.medium).clickable(enabled = !model.busy, role = Role.Button) {
        if (landscape && card.title.canResume()) model.resumeFromDiscover(card.title) else model.open(card.title)
    }
    val caption = if (landscape && card.resumeSeconds > 0) card.remainingSeconds?.let {
        if (it >= 60) "${(it / 60).toInt()} min left" else "${it.toInt()} s left"
    } else card.title.year?.toString()
    val copy: @Composable () -> Unit = {
        val episode = landscape && card.title.kind == "Episode"
        val seriesName = card.seriesName?.trim()?.takeIf { episode && it.isNotEmpty() }
        Text(seriesName ?: card.title.name, style = MaterialTheme.typography.titleMedium,
            maxLines = 3, overflow = TextOverflow.Ellipsis)
        if (episode) {
            val episodeLabel = listOfNotNull(card.title.episodeNumber(),
                card.title.name.takeIf { seriesName != null && it.isNotBlank() }).joinToString(" · ")
            if (episodeLabel.isNotEmpty()) Text(episodeLabel, style = MaterialTheme.typography.bodyMedium,
                maxLines = 2, overflow = TextOverflow.Ellipsis)
        }
        val metadata = listOfNotNull(caption, model.cardAccount(card.title)).joinToString(" · ")
        if (metadata.isNotEmpty()) Text(metadata, style = MaterialTheme.typography.bodySmall, color = Secondary)
        card.reason?.let { Text(it, color = Muted, style = MaterialTheme.typography.labelSmall) }
        if (model.downloadedCopy(card.title) != null) AvailabilityTag(true)
    }
    val art: @Composable () -> Unit = {
        Box {
            Poster(model, card.title, landscape)
            if (landscape && card.progress > 0) LinearProgressIndicator(progress = { card.progress },
                modifier = Modifier.align(Alignment.BottomCenter).fillMaxWidth().height(3.dp))
        }
    }
    if (landscape && LocalDensity.current.fontScale <= 1.5f) {
        Row(action.background(Panel).padding(10.dp), verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Box(Modifier.width(120.dp)) { art() }
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) { copy() }
        }
    } else Column(action, verticalArrangement = Arrangement.spacedBy(4.dp)) {
        art()
        copy()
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
                else Text("No results", color = Secondary)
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
        if (settings != null) {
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
