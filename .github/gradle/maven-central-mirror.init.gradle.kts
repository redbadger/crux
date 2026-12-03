// CI only: get Maven Central artifacts from Google's public mirror.
//
// Maven Central rate-limits the shared IP addresses of GitHub-hosted runners
// (HTTP 429). The example builds keep `mavenCentral()`, and this script changes
// the URL of each Maven Central repository in the settings. CI copies it to
// `~/.gradle/init.d/`.

val mirror = "https://maven-central.storage-download.googleapis.com/maven2/"

fun RepositoryHandler.useMirror() {
    withType<MavenArtifactRepository>().configureEach {
        if (url.host == "repo.maven.apache.org") {
            setUrl(mirror)
        }
    }
}

beforeSettings {
    pluginManagement.repositories.useMirror()
    dependencyResolutionManagement.repositories.useMirror()
}
