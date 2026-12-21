FROM grafana/alloy:v1.23.0@sha256:b209f37fad4426ba7ce4bc9911a5b4db3d369502543558845c7d3699fd48fb74
ARG BUILD_VERSION
ARG BUILD_ARCH
# The host tool passes the revision of these files, so it can tell which ones the
# running image was built from.
ARG HOMELAB_REVISION
LABEL io.hass.version="${BUILD_VERSION}" io.hass.type="app" io.hass.arch="${BUILD_ARCH}" homelab.revision="${HOMELAB_REVISION}"
COPY config.alloy /opt/homelab/config.alloy
COPY run.sh /opt/homelab/run.sh
RUN chmod 0555 /opt/homelab/run.sh && chmod 0444 /opt/homelab/config.alloy
ENTRYPOINT ["/bin/bash", "/opt/homelab/run.sh"]
CMD []
