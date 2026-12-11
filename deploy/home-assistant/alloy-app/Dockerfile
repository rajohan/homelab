FROM grafana/alloy:v1.22.1@sha256:74a1164f67d9ca7aa08e2d83cbe757bfcc1347376f89b90ac41ab1b668881ee9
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
